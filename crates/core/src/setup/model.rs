//! The setup state machine: the form's values, constructors for each
//! request, and applying input events.

use super::form::{FieldId, SetupFields, SetupInput, SetupOutcome, SetupTransition};
use super::request::SetupRequest;
use super::save::save_reauth;
use super::verify::{Credential, OAuthGrant, SignIn, Verified, VerifiedReauth, VerifyError};
use crate::engine::config::{AccountId, ConfigNeedsInput, DEFAULT_JMAP_SESSION_URL, HistorySync};

/// Where a new account's setup is: signing in, waiting for the server, or
/// confirming what it said. Other requests stay at `SignIn`.
#[derive(Debug, Clone)]
pub enum SetupStep {
    SignIn,
    Verifying,
    Confirm(Box<Verified>),
}

/// UI-agnostic setup state. Frontends read fields for rendering and call
/// [`update()`] with mapped input events.
pub struct SetupModel {
    pub request: SetupRequest,
    pub step: SetupStep,
    pub label: String,
    pub jmap_url: String,
    pub username: String,
    pub token: String,
    pub email: String,
    /// Background history sync. Not a text field: frontends that offer it
    /// set it directly; the rest keep what the account had.
    pub history_sync: HistorySync,
    pub active_field: FieldId,
    pub error: Option<String>,
}

impl SetupModel {
    /// Create a new setup model from a [`ConfigNeedsInput`] error.
    pub fn from_config_needs(needs: &ConfigNeedsInput) -> Self {
        let request = SetupRequest::from_config_needs(needs);
        match needs {
            ConfigNeedsInput::FullSetup => Self {
                request,
                step: SetupStep::SignIn,
                label: String::new(),
                jmap_url: DEFAULT_JMAP_SESSION_URL.into(),
                username: String::new(),
                token: String::new(),
                email: String::new(),
                history_sync: HistorySync::Off,
                active_field: FieldId::JmapUrl,
                error: None,
            },
            ConfigNeedsInput::TokenOnly {
                jmap_url,
                username,
                error,
                ..
            } => Self {
                request,
                step: SetupStep::SignIn,
                label: String::new(),
                jmap_url: jmap_url.clone(),
                username: username.clone(),
                token: String::new(),
                email: String::new(),
                history_sync: HistorySync::Off,
                active_field: FieldId::Token,
                error: error.clone(),
            },
            ConfigNeedsInput::OAuthReauth {
                jmap_url,
                username,
                label,
                error,
                ..
            } => Self {
                request,
                step: SetupStep::SignIn,
                label: label.clone(),
                jmap_url: jmap_url.clone(),
                username: username.clone(),
                token: String::new(),
                email: String::new(),
                history_sync: HistorySync::Off,
                active_field: FieldId::Token, // no editable fields, but need a default
                error: Some(error.clone()),
            },
        }
    }

    /// Create a setup model for editing an existing account.
    /// Token is intentionally left empty (must be re-entered).
    pub fn for_edit(account_id: AccountId, fields: SetupFields) -> Self {
        Self {
            request: SetupRequest::Edit {
                account_id,
                signs_in: fields.signs_in,
            },
            step: SetupStep::SignIn,
            label: fields.label,
            jmap_url: fields.jmap_url,
            username: fields.username,
            token: String::new(),
            email: fields.email,
            history_sync: fields.history_sync,
            active_field: FieldId::JmapUrl,
            error: None,
        }
    }

    /// Whether this setup requires an OAuth browser re-auth flow.
    /// Frontends should show an "Authorize with browser" button instead of
    /// (or in addition to) the normal form fields.
    pub fn is_reauth(&self) -> bool {
        matches!(self.request, SetupRequest::Reauth { .. })
    }

    /// The account ID for Reauth/TokenOnly/Edit requests.
    pub fn account_id(&self) -> Option<&str> {
        match &self.request {
            SetupRequest::Reauth { account_id, .. }
            | SetupRequest::TokenOnly { account_id, .. }
            | SetupRequest::Edit { account_id, .. } => Some(account_id),
            SetupRequest::Full => None,
        }
    }

    /// Title string for the setup dialog/form.
    pub fn title(&self) -> &str {
        match (&self.request, &self.step) {
            (SetupRequest::Full, SetupStep::SignIn) => "Add Account",
            (SetupRequest::Full, SetupStep::Verifying) => "Signing In…",
            (SetupRequest::Full, SetupStep::Confirm(_)) => "Confirm Account",
            (request, _) => request.title(),
        }
    }

    /// The fields that can be edited now: a new account's depend on its step.
    pub fn editable_fields(&self) -> &[FieldId] {
        match (&self.request, &self.step) {
            (SetupRequest::Full, SetupStep::SignIn) => FieldId::SIGN_IN,
            (SetupRequest::Full, SetupStep::Verifying) => &[],
            (SetupRequest::Full, SetupStep::Confirm(_)) => FieldId::CONFIRM,
            (request, _) => request.editable_fields(),
        }
    }

    /// The sign-in typed into the form (token and username).
    pub(super) fn typed_sign_in(&self) -> SignIn {
        SignIn {
            jmap_url: self.jmap_url.trim().to_string(),
            credential: Credential::Token {
                username: self.username.trim().to_string(),
                token: self.token.clone(),
            },
        }
    }
}

impl SetupModel {
    /// Whether a specific field is read-only.
    pub fn is_readonly(&self, field: FieldId) -> bool {
        !self.editable_fields().contains(&field)
    }

    /// Get the current value of a text field.
    pub fn field_value(&self, field: FieldId) -> &str {
        match field {
            FieldId::Label => &self.label,
            FieldId::JmapUrl => &self.jmap_url,
            FieldId::Username => &self.username,
            FieldId::Token => &self.token,
            FieldId::Email => &self.email,
        }
    }

    /// Mutable reference to a text field (None if readonly).
    fn field_mut(&mut self, field: FieldId) -> Option<&mut String> {
        if self.is_readonly(field) {
            return None;
        }
        match field {
            FieldId::Label => Some(&mut self.label),
            FieldId::JmapUrl => Some(&mut self.jmap_url),
            FieldId::Username => Some(&mut self.username),
            FieldId::Token => Some(&mut self.token),
            FieldId::Email => Some(&mut self.email),
        }
    }

    /// Process an input event. Returns what the UI should do next.
    pub fn update(&mut self, input: SetupInput) -> SetupTransition {
        match input {
            SetupInput::NextField => self.cycle_field(1),
            SetupInput::PrevField => self.cycle_field(-1),
            SetupInput::SetField(field, value) => {
                if !self.is_readonly(field) {
                    match field {
                        FieldId::Label => self.label = value,
                        FieldId::JmapUrl => self.jmap_url = value,
                        FieldId::Username => self.username = value,
                        FieldId::Token => self.token = value,
                        FieldId::Email => self.email = value,
                    }
                    self.error = None;
                }
            }
            SetupInput::InsertChar(c) => {
                if let Some(f) = self.field_mut(self.active_field) {
                    f.push(c);
                    self.error = None;
                }
            }
            SetupInput::Backspace => {
                if let Some(f) = self.field_mut(self.active_field) {
                    f.pop();
                }
            }
            SetupInput::Submit => {
                return self.try_submit();
            }
            SetupInput::Cancel => {
                return SetupTransition::Finished(SetupOutcome::Cancelled);
            }
            SetupInput::Back => {
                if let SetupStep::Confirm(_) = self.step {
                    self.step = SetupStep::SignIn;
                    self.active_field = FieldId::JmapUrl;
                    self.error = None;
                }
            }
            SetupInput::OAuthSignedIn(grant) => return self.oauth_signed_in(grant),
            SetupInput::Verified(result) => self.verified(result),
            SetupInput::ReauthVerified(result) => return self.reauth_verified(result),
        }
        SetupTransition::Continue
    }

    fn oauth_signed_in(&mut self, grant: OAuthGrant) -> SetupTransition {
        match &self.request {
            SetupRequest::Full => {
                self.step = SetupStep::Verifying;
                self.error = None;
                SetupTransition::Verify(SignIn {
                    jmap_url: self.jmap_url.trim().to_string(),
                    credential: Credential::OAuth(grant),
                })
            }
            SetupRequest::Reauth { account_id, .. } => {
                let account_id = account_id.clone();
                self.step = SetupStep::Verifying;
                self.error = None;
                SetupTransition::VerifyReauth { account_id, grant }
            }
            SetupRequest::TokenOnly { .. } | SetupRequest::Edit { .. } => SetupTransition::Continue,
        }
    }

    /// Whose mailbox the re-authorization opened: save it, or say why not
    /// and wait for another sign-in. An answer for another setup is dropped.
    fn reauth_verified(&mut self, result: Result<VerifiedReauth, VerifyError>) -> SetupTransition {
        let (SetupRequest::Reauth { account_id, .. }, SetupStep::Verifying) =
            (&self.request, &self.step)
        else {
            return SetupTransition::Continue;
        };
        let account_id = account_id.clone();
        let saved = match result {
            Ok(reauth) if reauth.account_id != account_id => return SetupTransition::Continue,
            Ok(reauth) => save_reauth(reauth),
            Err(e) => Err(e.to_string()),
        };
        self.step = SetupStep::SignIn;
        match saved {
            Ok(()) => SetupTransition::Finished(SetupOutcome::Configured { account_id }),
            Err(e) => {
                self.error = Some(e);
                SetupTransition::Continue
            }
        }
    }

    /// The server's answer: go on to confirm, prefilling what it suggests
    /// where nothing was typed, or back to signing in with its error. A late
    /// answer (after Back or Cancel) is dropped.
    fn verified(&mut self, result: Result<Verified, VerifyError>) {
        let SetupStep::Verifying = self.step else {
            return;
        };
        match result {
            Ok(verified) => {
                if self.label.trim().is_empty() {
                    self.label = verified.username.clone();
                }
                if self.email.trim().is_empty() {
                    self.email = verified.addresses.join(", ");
                }
                self.active_field = FieldId::Label;
                self.error = None;
                self.step = SetupStep::Confirm(Box::new(verified));
            }
            Err(e) => {
                self.step = SetupStep::SignIn;
                self.error = Some(e.to_string());
            }
        }
    }

    fn cycle_field(&mut self, direction: i32) {
        let fields = self.editable_fields();
        if fields.len() <= 1 {
            return;
        }
        if let Some(idx) = fields.iter().position(|&f| f == self.active_field) {
            let len = fields.len() as i32;
            let next = ((idx as i32 + direction).rem_euclid(len)) as usize;
            self.active_field = fields[next];
        }
    }
}

impl SetupRequest {
    fn title(&self) -> &'static str {
        match self {
            SetupRequest::Full => "Add Account",
            SetupRequest::TokenOnly { .. } => "Enter API Token",
            SetupRequest::Edit { .. } => "Edit Account",
            SetupRequest::Reauth { .. } => "Re-authorize Account",
        }
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
