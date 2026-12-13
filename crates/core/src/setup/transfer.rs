//! Signing in a host with no browser from one with (#151): the desktop
//! runs a new sign-in on the host's behalf and hands it over encrypted.
//!
//! - The host makes a one-time key (`GrantReceiver`, `age::pq`) and shows
//!   its public half and that half's fingerprint. The private half is only
//!   ever in that process's memory: an import that's interrupted takes it
//!   with it.
//! - The desktop signs in (a new client registration and authorization,
//!   never its own grant: -08 §6.4, one grant per device), checks the
//!   fingerprint with the user, and seals the grant to the key
//!   (`seal_grant`). It stores nothing.
//! - The host opens the blob and renews the grant at once (`Received::renew`),
//!   for fresh tokens of its own: the access token didn't travel, and the
//!   one-time key is gone once the import ends, so a copy of the blob left
//!   in a scrollback or clipboard can't be opened. (The refresh token that
//!   travelled is replaced too, but a server may still accept it: Stalwart
//!   does. The encryption is what protects it, not the renewal.)
//!
//! The encryption keeps the grant secret, but only the fingerprint says the
//! key is the host's: the key is copied over whatever channel the user has,
//! so both sides show the fingerprint and the desktop asks before sealing.

use std::io::{Read, Write};
use std::iter;
use std::str::FromStr;

use age::secrecy::ExposeSecret;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::verify::{Credential, OAuthGrant, SignIn};
use crate::engine::oauth_scopes::OAUTH_SCOPE;

/// The sealed format; a host refuses one it doesn't know.
const VERSION: u32 = 1;

/// Why a transfer failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TransferError {
    /// What was pasted as the host's key isn't one.
    #[error("That isn't a key from import-grant: {0}")]
    BadKey(String),
    /// The blob isn't for this key (another run of import-grant made it),
    /// or was changed or cut short.
    #[error("This grant wasn't sealed for this import (or was damaged): {0}")]
    NotForThisKey(String),
    /// The blob is from a version that seals differently.
    #[error("This grant was sealed by an incompatible version (format {0})")]
    Version(u32),
    /// The server refused to renew it: already used, or revoked.
    #[error(
        "The server refused this grant (already imported, or revoked): {0}. Run grant-for again"
    )]
    Refused(String),
    #[error("{0}")]
    Failed(String),
}

/// What travels: where the account is and the grant, without the access
/// token, which the host gets fresh by renewing.
#[derive(Serialize, Deserialize)]
struct Sealed {
    version: u32,
    jmap_url: String,
    issuer: String,
    client_id: String,
    resource: String,
    token_endpoint: String,
    refresh_token: String,
    /// What the desktop's sign-in was granted (#176); empty from a desktop
    /// that predates it: mail only.
    #[serde(default)]
    scope: String,
}

/// The host's side: a one-time key, kept in memory only.
pub struct GrantReceiver {
    key: age::pq::Identity,
}

impl Default for GrantReceiver {
    fn default() -> Self {
        Self::new()
    }
}

impl GrantReceiver {
    pub fn new() -> Self {
        Self {
            key: age::pq::Identity::generate(),
        }
    }

    /// The public half, for the desktop's `grant-for`.
    pub fn key(&self) -> String {
        self.key.to_public().to_string()
    }

    /// What the user compares with what `grant-for` shows.
    pub fn fingerprint(&self) -> String {
        fingerprint_of(&self.key())
    }

    /// Open what `seal_grant` made for this key. The key is spent either
    /// way: one import per key.
    pub fn open(self, armored: &str) -> Result<Received, TransferError> {
        let reader = age::armor::ArmoredReader::new(armored.trim().as_bytes());
        let not_ours = |e: &dyn std::fmt::Display| TransferError::NotForThisKey(e.to_string());
        let decryptor = age::Decryptor::new(reader).map_err(|e| not_ours(&e))?;
        let mut plain = vec![];
        decryptor
            .decrypt(iter::once(&self.key as &dyn age::Identity))
            .map_err(|e| not_ours(&e))?
            .read_to_end(&mut plain)
            .map_err(|e| not_ours(&e))?;
        let sealed: Sealed = serde_json::from_slice(&plain)
            .map_err(|e| TransferError::Failed(format!("the grant's contents: {e}")))?;
        if sealed.version != VERSION {
            return Err(TransferError::Version(sealed.version));
        }
        Ok(Received(sealed))
    }
}

/// An opened grant, not yet renewed.
pub struct Received(Sealed);

impl Received {
    pub fn jmap_url(&self) -> &str {
        &self.0.jmap_url
    }

    /// Renew the grant: fresh tokens for this host. What comes back signs
    /// in (`setup::verify`); until it's saved, its refresh token is only in
    /// memory.
    pub async fn renew(self) -> Result<SignIn, TransferError> {
        let s = self.0;
        let tokens = neverlight_mail_oauth::refresh_access_token(
            &s.token_endpoint,
            &s.client_id,
            &s.refresh_token,
            neverlight_mail_oauth::ScopeRequest {
                required: OAUTH_SCOPE,
                optional: &s.scope,
            },
            &s.resource,
        )
        .await
        .map_err(|e| match e {
            neverlight_mail_oauth::OAuthError::Token { .. } => {
                TransferError::Refused(e.to_string())
            }
            e => TransferError::Failed(format!("Couldn't renew the grant: {e}")),
        })?;
        Ok(SignIn {
            jmap_url: s.jmap_url,
            credential: Credential::OAuth(OAuthGrant {
                issuer: s.issuer,
                client_id: s.client_id,
                resource: s.resource,
                token_endpoint: s.token_endpoint,
                access_token: tokens.access_token,
                // A server that doesn't rotate keeps the one that travelled.
                refresh_token: tokens.refresh_token.unwrap_or(s.refresh_token),
                scope: tokens.scope,
            }),
        })
    }
}

/// The fingerprint of a key `import-grant` showed, to check with the user;
/// `BadKey` if it isn't one.
pub fn key_fingerprint(key: &str) -> Result<String, TransferError> {
    parse_key(key)?;
    Ok(fingerprint_of(key.trim()))
}

/// Seal a grant the desktop just signed in for the host with `key`, as
/// armored text to paste into the host's `import-grant`.
pub fn seal_grant(jmap_url: &str, grant: &OAuthGrant, key: &str) -> Result<String, TransferError> {
    let recipient = parse_key(key)?;
    let sealed = Sealed {
        version: VERSION,
        jmap_url: jmap_url.trim().into(),
        issuer: grant.issuer.clone(),
        client_id: grant.client_id.clone(),
        resource: grant.resource.clone(),
        token_endpoint: grant.token_endpoint.clone(),
        refresh_token: grant.refresh_token.clone(),
        scope: grant.scope.clone(),
    };
    let json = age::secrecy::SecretString::from(
        serde_json::to_string(&sealed).map_err(|e| TransferError::Failed(e.to_string()))?,
    );
    let fail = |e: &dyn std::fmt::Display| TransferError::Failed(format!("encrypt: {e}"));
    let encryptor = age::Encryptor::with_recipients(iter::once(&recipient as &dyn age::Recipient))
        .map_err(|e| fail(&e))?;
    let mut out = vec![];
    let armor = age::armor::ArmoredWriter::wrap_output(&mut out, age::armor::Format::AsciiArmor)
        .map_err(|e| fail(&e))?;
    let mut writer = encryptor.wrap_output(armor).map_err(|e| fail(&e))?;
    writer
        .write_all(json.expose_secret().as_bytes())
        .map_err(|e| fail(&e))?;
    writer
        .finish()
        .and_then(|armor| armor.finish())
        .map_err(|e| fail(&e))?;
    String::from_utf8(out).map_err(|e| fail(&e))
}

fn parse_key(key: &str) -> Result<age::pq::Recipient, TransferError> {
    age::pq::Recipient::from_str(key.trim()).map_err(|e| TransferError::BadKey(e.to_string()))
}

/// 80 bits of the key's SHA-256, in groups of four hex digits: short
/// enough to read out, long enough that no one makes a key to match.
fn fingerprint_of(key: &str) -> String {
    let digest = Sha256::digest(key.as_bytes());
    let hex: String = digest[..10].iter().map(|b| format!("{b:02x}")).collect();
    hex.as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
#[path = "transfer_tests.rs"]
mod tests;
