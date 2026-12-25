//! Signing a new account in before anything is saved: connect with what
//! was typed (or the browser sign-in's tokens), ask the server who the
//! account is and which addresses it sends as, and refuse one already set
//! up (#26). A wrong URL or token fails here, not after the save; the
//! addresses fill in the From field (#128).

use std::fmt;
use std::path::Path;

use super::validate::validate_jmap_url;
use crate::engine::account_identity::{
    Known, NewAccount, ServerIdentity, Unconfirmed, ensure_new, ensure_same,
};
use crate::engine::config::{AuthBackend, FileAccountConfig, MultiAccountFileConfig, config_dir};
use crate::engine::error::Failure;
use crate::engine::session::JmapSession;
use crate::engine::submit;

/// A browser sign-in's result (OAuth): where the grant came from and its tokens.
#[derive(Clone)]
pub struct OAuthGrant {
    pub issuer: String,
    pub client_id: String,
    pub resource: String,
    pub token_endpoint: String,
    pub access_token: String,
    pub refresh_token: String,
    /// What the sign-in was granted (the token answer's `scope`, #176).
    pub scope: String,
}

impl fmt::Debug for OAuthGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OAuthGrant({})", self.issuer)
    }
}

/// How a new account signs in.
#[derive(Clone)]
pub enum Credential {
    /// An API token or app password, with the username it goes with.
    Token { username: String, token: String },
    /// A browser sign-in.
    OAuth(OAuthGrant),
}

/// What setup signs a new account in with.
#[derive(Clone)]
pub struct SignIn {
    pub jmap_url: String,
    pub credential: Credential,
}

// No secrets in logs or debug output.
impl fmt::Debug for SignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let how = match &self.credential {
            Credential::Token { username, .. } => format!("token for {username}"),
            Credential::OAuth(_) => "browser sign-in".into(),
        };
        write!(f, "SignIn({}, {how})", self.jmap_url)
    }
}

impl SignIn {
    /// The typed username (empty for a browser sign-in).
    fn typed_username(&self) -> &str {
        match &self.credential {
            Credential::Token { username, .. } => username,
            Credential::OAuth(_) => "",
        }
    }

    pub(super) fn validate(&self) -> Result<(), VerifyError> {
        if let Some(e) = validate_jmap_url(&self.jmap_url) {
            return Err(VerifyError::Invalid(e));
        }
        match &self.credential {
            Credential::Token { username, .. } if username.trim().is_empty() => {
                Err(VerifyError::Invalid("Username is required".into()))
            }
            Credential::Token { token, .. } if token.is_empty() => {
                Err(VerifyError::Invalid("API token is required".into()))
            }
            Credential::Token { .. } | Credential::OAuth(_) => Ok(()),
        }
    }
}

/// A signed-in account, not yet saved: what the server says it is.
#[derive(Clone)]
pub struct Verified {
    pub(super) sign_in: SignIn,
    pub(super) identity: ServerIdentity,
    /// Who the server says is signed in (the session's `username`).
    pub username: String,
    /// The addresses the server says the account sends as
    /// (`submit::own_addresses`): its identities', else the username. May
    /// be empty, and then the user must give one.
    pub addresses: Vec<String>,
}

impl fmt::Debug for Verified {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Verified({:?} as {}, {:?})",
            self.sign_in, self.username, self.addresses
        )
    }
}

/// Why a new account didn't sign in.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VerifyError {
    /// A field is missing or malformed.
    #[error("{0}")]
    Invalid(String),
    /// The server refused or couldn't be reached.
    #[error("Couldn't sign in: {}", .0.message)]
    SignIn(Failure),
    /// The account is already set up.
    #[error("{0}")]
    Duplicate(String),
    /// The config file couldn't be read.
    #[error("{0}")]
    Config(String),
}

/// Sign a new account in and learn what the server says it is. Nothing is
/// stored.
pub async fn verify(sign_in: SignIn) -> Result<Verified, VerifyError> {
    sign_in.validate()?;
    let jmap_url = sign_in.jmap_url.trim();
    let connected = match &sign_in.credential {
        Credential::Token { username, token } => {
            JmapSession::connect_with_app_password(jmap_url, username.trim(), token).await
        }
        Credential::OAuth(grant) => {
            JmapSession::connect_with_token(jmap_url, &grant.access_token).await
        }
    };
    let (session, client) = connected.map_err(|e| VerifyError::SignIn(Failure::from(e)))?;
    let identity = ServerIdentity::of(&session);

    let multi = MultiAccountFileConfig::load()
        .map_err(VerifyError::Config)?
        .unwrap_or_default();
    let new = NewAccount {
        jmap_url,
        username: sign_in.typed_username().trim(),
        identity: Some(&identity),
    };
    ensure_new(&multi.accounts, &new).map_err(VerifyError::Duplicate)?;

    // A server without submission has no identities: the username may still
    // be an address.
    let identities = submit::get_identities(&client).await.unwrap_or_default();
    let addresses = submit::own_addresses(&identities, &client.signed_in_as());
    Ok(Verified {
        username: session.username.clone(),
        addresses,
        identity,
        sign_in: SignIn {
            jmap_url: jmap_url.to_string(),
            credential: sign_in.credential,
        },
    })
}

/// A browser re-authorization that opened the account's own mailbox, not
/// yet saved. Only `verify_reauth` makes one, so `save_reauth` can't store
/// a grant nobody checked.
#[derive(Clone)]
pub struct VerifiedReauth {
    pub(super) account_id: String,
    pub(super) jmap_url: String,
    pub(super) identity: ServerIdentity,
    pub(super) grant: OAuthGrant,
    asked: Asked,
}

/// Whether the user must say that the mailbox is the account's.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Asked {
    NoNeed,
    ToAsk(Unconfirmed),
    Confirmed,
}

impl fmt::Debug for VerifiedReauth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VerifiedReauth({}, {:?})", self.account_id, self.grant)
    }
}

impl VerifiedReauth {
    /// What to ask before saving, when the account has nothing to tell
    /// whose mailbox it should open.
    pub fn question(&self) -> Option<String> {
        match &self.asked {
            Asked::ToAsk(ask) => Some(ask.question()),
            Asked::NoNeed | Asked::Confirmed => None,
        }
    }

    /// The user said yes to [`question`](Self::question).
    pub fn confirmed(self) -> Self {
        Self {
            asked: Asked::Confirmed,
            ..self
        }
    }

    /// Whether it's still for `account` as the config file has it.
    pub(super) fn check(&self, account: &FileAccountConfig) -> Result<(), String> {
        let browser = matches!(account.auth, AuthBackend::OAuth { .. });
        if !browser || account.jmap_url != self.jmap_url {
            return Err("The account changed during the sign-in; sign in again".into());
        }
        match ensure_same(account, &self.identity).map_err(|e| e.to_string())? {
            Known::Unconfirmed if self.asked != Asked::Confirmed => {
                Err("Nobody confirmed that this is the account's mailbox".into())
            }
            Known::Unconfirmed | Known::Same => Ok(()),
        }
    }
}

/// Ask the server whose mailbox a re-authorization's `grant` opens, and
/// refuse any but the account's own: the browser may be signed in as
/// someone else. Nothing is stored; the old grant stays.
pub async fn verify_reauth(
    account_id: &str,
    grant: OAuthGrant,
) -> Result<VerifiedReauth, VerifyError> {
    verify_reauth_in(&config_dir(), account_id, grant).await
}

pub(super) async fn verify_reauth_in(
    dir: &Path,
    account_id: &str,
    grant: OAuthGrant,
) -> Result<VerifiedReauth, VerifyError> {
    let mut multi = MultiAccountFileConfig::load_in(dir)
        .map_err(VerifyError::Config)?
        .unwrap_or_default();
    let account = multi.account_mut(account_id).map_err(VerifyError::Config)?;
    let identity = ServerIdentity::fetch_with_token(&account.jmap_url, &grant.access_token)
        .await
        .map_err(|e| VerifyError::SignIn(Failure::from(e)))?;
    let asked = match ensure_same(account, &identity) {
        Ok(Known::Same) => Asked::NoNeed,
        Ok(Known::Unconfirmed) => Asked::ToAsk(Unconfirmed::new(account, &identity)),
        Err(e) => return Err(VerifyError::Invalid(e.to_string())),
    };
    Ok(VerifiedReauth {
        account_id: account_id.to_owned(),
        jmap_url: account.jmap_url.clone(),
        identity,
        grant,
        asked,
    })
}
