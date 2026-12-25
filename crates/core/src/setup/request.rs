//! What prompted setup, and which fields that leaves editable.

use super::form::{FieldId, SignsIn};
use crate::engine::account_identity::Unconfirmed;
use crate::engine::config::{AccountId, ConfigNeedsInput};

/// What prompted the setup — drives which fields are editable.
#[derive(Debug, Clone)]
pub enum SetupRequest {
    /// No config file exists — full account creation.
    Full,
    /// Config exists but token can't be resolved.
    TokenOnly {
        account_id: AccountId,
        jmap_url: String,
        username: String,
        reason: Option<String>,
    },
    /// Editing an existing account (all fields, pre-filled).
    Edit {
        account_id: AccountId,
        signs_in: SignsIn,
    },
    /// OAuth refresh token is stale — need browser re-auth.
    /// No fields are editable; the UI should show account info (read-only)
    /// and an "Authorize with browser" button.
    Reauth {
        account_id: AccountId,
        jmap_url: String,
        username: String,
        reason: String,
    },
    /// The sign-in works; is the mailbox it opens the account's?
    /// `SetupModel::question` asks, Submit is yes.
    ConfirmMailbox(Unconfirmed),
}

impl SetupRequest {
    /// Build from the error returned by `resolve_all_accounts()`.
    pub fn from_config_needs(needs: &ConfigNeedsInput) -> Self {
        match needs {
            ConfigNeedsInput::FullSetup => Self::Full,
            ConfigNeedsInput::TokenOnly {
                account_id,
                jmap_url,
                username,
                error,
            } => Self::TokenOnly {
                account_id: account_id.clone(),
                jmap_url: jmap_url.clone(),
                username: username.clone(),
                reason: error.clone(),
            },
            ConfigNeedsInput::OAuthReauth {
                account_id,
                jmap_url,
                username,
                error,
                ..
            } => Self::Reauth {
                account_id: account_id.clone(),
                jmap_url: jmap_url.clone(),
                username: username.clone(),
                reason: error.clone(),
            },
            ConfigNeedsInput::ConfirmMailbox(ask) => Self::ConfirmMailbox(ask.clone()),
        }
    }

    /// Which fields the operator can edit.
    pub fn editable_fields(&self) -> &[FieldId] {
        match self {
            Self::Full
            | Self::Edit {
                signs_in: SignsIn::Token,
                ..
            } => FieldId::FULL,
            Self::Edit {
                signs_in: SignsIn::Browser,
                ..
            } => FieldId::BROWSER_EDIT,
            Self::TokenOnly { .. } => FieldId::TOKEN_ONLY,
            Self::ConfirmMailbox(_) => &[],
            Self::Reauth { .. } => &[], // No editable fields — OAuth browser flow only
        }
    }

    /// Whether a given field is read-only in this request mode.
    pub fn is_readonly(&self, field: FieldId) -> bool {
        !self.editable_fields().contains(&field)
    }
}
