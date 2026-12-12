//! The setup state machine: the form's values, constructors for each
//! request, and applying input events.

use super::form::{FieldId, SetupFields, SetupInput, SetupOutcome, SetupTransition};
use super::request::SetupRequest;
use crate::engine::config::{AccountId, ConfigNeedsInput, DEFAULT_JMAP_SESSION_URL, HistorySync};

/// UI-agnostic setup state. Frontends read fields for rendering and call
/// [`update()`] with mapped input events.
pub struct SetupModel {
    pub request: SetupRequest,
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
            request: SetupRequest::Edit { account_id },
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
            | SetupRequest::Edit { account_id } => Some(account_id),
            SetupRequest::Full => None,
        }
    }

    /// Title string for the setup dialog/form.
    pub fn title(&self) -> &str {
        match &self.request {
            SetupRequest::Full => "Account Setup",
            SetupRequest::TokenOnly { .. } => "Enter API Token",
            SetupRequest::Edit { .. } => "Edit Account",
            SetupRequest::Reauth { .. } => "Re-authorize Account",
        }
    }

    /// Whether a specific field is read-only.
    pub fn is_readonly(&self, field: FieldId) -> bool {
        self.request.is_readonly(field)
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
        }
        SetupTransition::Continue
    }

    fn cycle_field(&mut self, direction: i32) {
        let fields = self.request.editable_fields();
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
