//! A refresh token kept together with the grant it was issued to, as one
//! secret. Two processes can hold tokens of two sign-ins to one account, and
//! the config file has only the last sign-in's grant: a token sent with that
//! one could reach a server it was never meant for.

use serde::{Deserialize, Serialize};

/// Marks a secret that carries its grant; no refresh token starts with it.
/// Without it, the secret is a bare token from an older version.
const PREFIX: &str = "neverlight-grant-1:";

/// What a refresh token was issued to: a server refuses it from another
/// client, just as if it were dead (RFC 6749 §5.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct IssuedTo {
    pub(crate) token_endpoint: String,
    pub(crate) client_id: String,
    pub(crate) resource: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) scope: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Issued {
    pub(crate) token: String,
    pub(crate) grant: IssuedTo,
}

/// Never prints the token (-08 §9).
impl std::fmt::Debug for Issued {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Issued {{ grant: {:?} }}", self.grant)
    }
}

/// What a stored secret is.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Kept {
    WithGrant(Issued),
    Bare,
    /// Marked as carrying its grant, but it can't be read.
    Garbled,
}

/// Which grant goes with a bare token.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum BareGrant {
    /// The config file's: nobody has signed in since tokens carry theirs.
    Saved(IssuedTo),
    /// Nothing says, so it's never sent.
    Unknown,
    /// This store has no config file; the caller knows (tests).
    AsAsked,
}

impl Issued {
    pub(crate) fn secret(&self) -> Result<String, String> {
        serde_json::to_string(self)
            .map(|json| format!("{PREFIX}{json}"))
            .map_err(|e| format!("Couldn't store the refresh token: {e}"))
    }

    pub(crate) fn read(secret: &str) -> Kept {
        match secret.strip_prefix(PREFIX) {
            None => Kept::Bare,
            Some(json) => serde_json::from_str(json).map_or(Kept::Garbled, Kept::WithGrant),
        }
    }

    /// The refresh token in `secret`, by itself.
    pub(crate) fn token_in(secret: &str) -> String {
        match Self::read(secret) {
            Kept::WithGrant(issued) => issued.token,
            Kept::Bare | Kept::Garbled => secret.to_string(),
        }
    }
}
