//! The setup form's vocabulary: its fields, the input events frontends map
//! theirs to, and what the model tells them back.

use super::verify::{OAuthGrant, SignIn, Verified, VerifiedReauth, VerifyError};
use crate::engine::config::{AccountId, HistorySync};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldId {
    Label,
    JmapUrl,
    Username,
    Token,
    Email,
}

impl FieldId {
    /// All fields in tab order for full setup.
    pub const FULL: &[FieldId] = &[
        Self::Label,
        Self::JmapUrl,
        Self::Username,
        Self::Token,
        Self::Email,
    ];

    /// A new account's first step: signing in.
    pub const SIGN_IN: &[FieldId] = &[Self::JmapUrl, Self::Username, Self::Token];

    /// A new account's second step: what the server suggested, to confirm.
    pub const CONFIRM: &[FieldId] = &[Self::Label, Self::Email];

    /// An account that signs in through the browser, edited: the sign-in
    /// decides the server and who's signed in (#154).
    pub const BROWSER_EDIT: &[FieldId] = &[Self::Label, Self::Email];

    /// Editable fields in token-only mode.
    pub const TOKEN_ONLY: &[FieldId] = &[Self::Token];

    /// Whether this field holds secret content (render masked).
    pub fn is_secret(self) -> bool {
        matches!(self, Self::Token)
    }

    /// Whether this field is a boolean toggle rather than text.
    pub fn is_toggle(self) -> bool {
        false
    }
}

/// Input events the UI maps its native events to.
#[derive(Debug, Clone)]
pub enum SetupInput {
    /// Tab / move to next editable field.
    NextField,
    /// Shift-Tab / move to previous editable field.
    PrevField,
    /// Set a field's entire value (for widget-based UIs like COSMIC).
    SetField(FieldId, String),
    /// Insert a character at cursor (for keystroke-based UIs like TUI).
    InsertChar(char),
    /// Delete last character from active text field.
    Backspace,
    /// The step's action: sign in (a new account's first step), or save.
    Submit,
    /// Back from a new account's confirm step to signing in.
    Back,
    /// A browser sign-in finished (the app ran the OAuth flow): sign the
    /// new account in with it, or check a re-authorization.
    OAuthSignedIn(OAuthGrant),
    /// What `setup::verify` returned for the `Verify` transition.
    Verified(Result<Verified, VerifyError>),
    /// What `setup::verify_reauth` returned for `VerifyReauth`.
    ReauthVerified(Result<VerifiedReauth, VerifyError>),
    /// Abort setup.
    Cancel,
}

/// What the UI should do after processing input.
#[derive(Debug, Clone)]
pub enum SetupTransition {
    /// Keep showing the form.
    Continue,
    /// Run `setup::verify` with this and send back `SetupInput::Verified`.
    /// The form shows the new account signing in meanwhile.
    Verify(SignIn),
    /// Run `setup::verify_reauth` with these and send back
    /// `SetupInput::ReauthVerified`.
    VerifyReauth {
        account_id: AccountId,
        grant: OAuthGrant,
    },
    /// Setup is done — UI should exit the form.
    Finished(SetupOutcome),
}

/// Final result of the setup flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupOutcome {
    /// Config was written. Re-resolve accounts and proceed.
    Configured { account_id: AccountId },
    /// Operator cancelled. Exit gracefully.
    Cancelled,
}

/// Pre-filled field values for the Edit flow.
pub struct SetupFields {
    pub label: String,
    pub jmap_url: String,
    pub username: String,
    pub email: String,
    pub history_sync: HistorySync,
    pub signs_in: SignsIn,
}

/// How an account being edited signs in, which decides what an edit can
/// change (#154).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignsIn {
    /// An app password or API token, with a username: all can change, a
    /// new server or username with a new token.
    Token,
    /// Through the browser: the sign-in decides the server and who's signed
    /// in, so only the label and addresses change.
    Browser,
}
