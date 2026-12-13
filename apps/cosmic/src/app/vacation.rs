//! The auto-reply (#178, core `vacation`). Each account's is read after its
//! folders sync; while one is on, the sidebar says so under the account. The
//! account header's auto-reply button opens a dialog on core's
//! `VacationForm`: on or off, the first day away, the day back, the
//! subject, and the text.

use cosmic::Element;
use cosmic::app::Task;
use cosmic::iced::Length;
use cosmic::widget;
use cosmic::widget::text_editor;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::policy::Doing;
use neverlight_mail_core::vacation::{
    self, AutoReply, VacationError, VacationForm, VacationResponse,
};

use super::{AppModel, Message};

/// What the app knows of an account's auto-reply.
#[derive(Debug, Clone, Default)]
pub enum AutoReplyState {
    /// Not read yet (or the last read failed).
    #[default]
    Unknown,
    /// Its server (or its sign-in) doesn't offer one.
    NotOffered,
    Known(VacationResponse),
}

impl AutoReplyState {
    /// What it does now, while it's on (core's `summary`).
    pub fn summary(&self) -> Option<String> {
        match self {
            AutoReplyState::Known(v) => v.summary(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum AutoReplyMsg {
    /// Read after the account's folders synced, for the sidebar.
    Checked(String, Result<Option<VacationResponse>, Failure>),
    /// Open the dialog for this account.
    Open(String),
    Loaded(String, Result<Option<VacationResponse>, Failure>),
    Toggled(bool),
    FromChanged(String),
    BackChanged(String),
    SubjectChanged(String),
    TextAction(text_editor::Action),
    Save,
    Saved(String, VacationResponse, Result<(), SaveError>),
    Cancel,
}

/// Why a save didn't happen.
#[derive(Debug, Clone)]
pub enum SaveError {
    /// Refused before sending: a window that ends before it starts, or no
    /// auto-reply on this server.
    Refused(String),
    Server(Failure),
}

/// The open dialog.
pub struct AutoReplyDialog {
    account_id: String,
    step: DialogStep,
}

enum DialogStep {
    Loading,
    Editing(Form),
    Saving(Form),
}

struct Form {
    /// As read: a day left as it was keeps its time.
    was: VacationResponse,
    fields: VacationForm,
    text: text_editor::Content,
    /// Why the last save didn't happen.
    error: Option<String>,
}

impl Form {
    fn new(was: VacationResponse) -> Self {
        let fields = VacationForm::new(&was);
        Form {
            text: text_editor::Content::with_text(&fields.text),
            fields,
            was,
            error: None,
        }
    }

    fn response(&self) -> Result<VacationResponse, String> {
        let fields = VacationForm {
            text: self.text.text().trim_end_matches('\n').to_owned(),
            ..self.fields.clone()
        };
        fields.response(&self.was).map_err(|e| e.to_string())
    }
}

impl AppModel {
    /// After an account's folders sync: read its auto-reply for the sidebar.
    pub(super) fn check_auto_reply(&self, account_id: &str) -> Task<Message> {
        let Some(client) = self
            .account_index(account_id)
            .and_then(|i| self.accounts[i].client.clone())
        else {
            return Task::none();
        };
        let account_id = account_id.to_owned();
        cosmic::task::future(async move {
            let result = vacation::get(&client).await.map_err(Failure::from);
            Message::AutoReply(AutoReplyMsg::Checked(account_id, result))
        })
    }

    pub(super) fn handle_auto_reply(&mut self, msg: AutoReplyMsg) -> Task<Message> {
        match msg {
            AutoReplyMsg::Checked(account_id, result) => {
                match result {
                    Ok(found) => self.note_auto_reply(&account_id, found),
                    // Only the sidebar's notice is missing; nothing to retry.
                    Err(e) => log::warn!("Reading the auto-reply failed: {e}"),
                }
                Task::none()
            }
            AutoReplyMsg::Open(account_id) => self.open_auto_reply(account_id),
            AutoReplyMsg::Loaded(account_id, result) => self.auto_reply_loaded(account_id, result),
            AutoReplyMsg::Save => self.save_auto_reply(),
            AutoReplyMsg::Saved(account_id, saved, result) => {
                self.auto_reply_saved(account_id, saved, result)
            }
            AutoReplyMsg::Cancel => {
                // Not while saving: the answer would have nowhere to go.
                if !matches!(
                    self.auto_reply.as_ref().map(|d| &d.step),
                    Some(DialogStep::Saving(_))
                ) {
                    self.auto_reply = None;
                }
                Task::none()
            }
            edit => {
                let Some(DialogStep::Editing(form)) = self.auto_reply.as_mut().map(|d| &mut d.step)
                else {
                    return Task::none();
                };
                match edit {
                    AutoReplyMsg::Toggled(on) => {
                        form.fields.reply = match on {
                            true => AutoReply::On,
                            false => AutoReply::Off,
                        }
                    }
                    AutoReplyMsg::FromChanged(v) => form.fields.from = v,
                    AutoReplyMsg::BackChanged(v) => form.fields.back = v,
                    AutoReplyMsg::SubjectChanged(v) => form.fields.subject = v,
                    AutoReplyMsg::TextAction(action) => form.text.perform(action),
                    _ => {}
                }
                Task::none()
            }
        }
    }

    fn open_auto_reply(&mut self, account_id: String) -> Task<Message> {
        let Some(idx) = self.account_index(&account_id) else {
            return Task::none();
        };
        let Some(client) = self.accounts[idx].client.clone() else {
            self.status_message = format!("{} isn't connected", self.accounts[idx].config.label);
            return Task::none();
        };
        self.auto_reply = Some(AutoReplyDialog {
            account_id: account_id.clone(),
            step: DialogStep::Loading,
        });
        cosmic::task::future(async move {
            let result = vacation::get(&client).await.map_err(Failure::from);
            Message::AutoReply(AutoReplyMsg::Loaded(account_id, result))
        })
    }

    fn auto_reply_loaded(
        &mut self,
        account_id: String,
        result: Result<Option<VacationResponse>, Failure>,
    ) -> Task<Message> {
        let loading = self
            .auto_reply
            .as_ref()
            .is_some_and(|d| d.account_id == account_id && matches!(d.step, DialogStep::Loading));
        if !loading {
            return Task::none(); // closed, or opened for another account
        }
        match result {
            Ok(Some(found)) => {
                self.note_auto_reply(&account_id, Some(found.clone()));
                self.auto_reply = Some(AutoReplyDialog {
                    account_id,
                    step: DialogStep::Editing(Form::new(found)),
                });
                Task::none()
            }
            Ok(None) => {
                self.note_auto_reply(&account_id, None);
                self.auto_reply = None;
                self.status_message = format!(
                    "{} has no auto-reply here (its server, or its sign-in, doesn't offer one)",
                    self.account_label(&account_id)
                );
                Task::none()
            }
            Err(e) => {
                self.auto_reply = None;
                self.status_message = format!("Couldn't read the auto-reply: {e}");
                match self.account_index(&account_id) {
                    Some(idx) => self.handle_failure(idx, &e, Doing::Action),
                    None => Task::none(),
                }
            }
        }
    }

    fn save_auto_reply(&mut self) -> Task<Message> {
        let Some(account_id) = self.auto_reply.as_ref().map(|d| d.account_id.clone()) else {
            return Task::none();
        };
        let client = self
            .account_index(&account_id)
            .and_then(|i| self.accounts[i].client.clone());
        let Some(dialog) = self.auto_reply.as_mut() else {
            return Task::none();
        };
        let DialogStep::Editing(form) = &mut dialog.step else {
            return Task::none();
        };
        let saved = match form.response() {
            Ok(saved) => saved,
            Err(why) => {
                form.error = Some(why);
                return Task::none();
            }
        };
        let Some(client) = client else {
            form.error = Some("The account isn't connected".into());
            return Task::none();
        };
        let DialogStep::Editing(form) = std::mem::replace(&mut dialog.step, DialogStep::Loading)
        else {
            return Task::none();
        };
        dialog.step = DialogStep::Saving(form);
        cosmic::task::future(async move {
            let result = vacation::set(&client, &saved).await.map_err(|e| match e {
                VacationError::Server(e) => SaveError::Server(Failure::from(e)),
                refused => SaveError::Refused(refused.to_string()),
            });
            Message::AutoReply(AutoReplyMsg::Saved(account_id, saved, result))
        })
    }

    fn auto_reply_saved(
        &mut self,
        account_id: String,
        saved: VacationResponse,
        result: Result<(), SaveError>,
    ) -> Task<Message> {
        let Some(dialog) = self.auto_reply.as_mut() else {
            return Task::none();
        };
        let DialogStep::Saving(mut form) = std::mem::replace(&mut dialog.step, DialogStep::Loading)
        else {
            return Task::none();
        };
        match result {
            Ok(()) => {
                self.status_message = match saved.summary() {
                    None => "Auto-reply off".into(),
                    Some(what) => format!("Auto-reply saved: {what}"),
                };
                self.note_auto_reply(&account_id, Some(saved));
                self.auto_reply = None;
                Task::none()
            }
            Err(SaveError::Refused(why)) => {
                form.error = Some(why);
                dialog.step = DialogStep::Editing(form);
                Task::none()
            }
            Err(SaveError::Server(e)) => {
                form.error = Some(format!("Couldn't save: {e}"));
                dialog.step = DialogStep::Editing(form);
                match self.account_index(&account_id) {
                    Some(idx) => self.handle_failure(idx, &e, Doing::Action),
                    None => Task::none(),
                }
            }
        }
    }

    fn note_auto_reply(&mut self, account_id: &str, found: Option<VacationResponse>) {
        let Some(idx) = self.account_index(account_id) else {
            return;
        };
        self.accounts[idx].auto_reply = match found {
            Some(v) => AutoReplyState::Known(v),
            None => AutoReplyState::NotOffered,
        };
    }

    fn account_label(&self, account_id: &str) -> String {
        self.account_index(account_id)
            .map(|i| self.accounts[i].config.label.clone())
            .unwrap_or_else(|| account_id.to_owned())
    }

    /// The dialog, while open.
    pub(super) fn auto_reply_dialog(&self) -> Option<Element<'_, Message>> {
        let dialog = self.auto_reply.as_ref()?;
        let title = format!("Auto-reply: {}", self.account_label(&dialog.account_id));
        let cancel =
            widget::button::standard("Cancel").on_press(Message::AutoReply(AutoReplyMsg::Cancel));
        let (form, saving) = match &dialog.step {
            DialogStep::Loading => {
                return Some(
                    widget::dialog()
                        .title(title)
                        .body("Reading the auto-reply…")
                        .secondary_action(cancel)
                        .into(),
                );
            }
            DialogStep::Editing(form) => (form, false),
            DialogStep::Saving(form) => (form, true),
        };
        let msg = |f: fn(String) -> AutoReplyMsg| move |v| Message::AutoReply(f(v));
        let fields = &form.fields;
        let controls = widget::Column::new()
            .spacing(12)
            .push(
                widget::toggler(fields.reply == AutoReply::On)
                    .label("Reply automatically".to_string())
                    .on_toggle(|on| Message::AutoReply(AutoReplyMsg::Toggled(on))),
            )
            .push(
                widget::text_input("Now", &fields.from)
                    .label("First day away (YYYY-MM-DD)")
                    .on_input(msg(AutoReplyMsg::FromChanged)),
            )
            .push(
                widget::text_input("Until turned off", &fields.back)
                    .label("Back on (YYYY-MM-DD; replies stop as it starts)")
                    .on_input(msg(AutoReplyMsg::BackChanged)),
            )
            .push(
                widget::text_input("The server's", &fields.subject)
                    .label("Subject")
                    .on_input(msg(AutoReplyMsg::SubjectChanged)),
            )
            .push(
                widget::text_editor::text_editor(&form.text)
                    .placeholder("The reply")
                    .on_action(|a| Message::AutoReply(AutoReplyMsg::TextAction(a)))
                    .height(Length::Fixed(160.0)),
            );
        let save = match saving {
            true => widget::button::suggested("Saving…"),
            false => {
                widget::button::suggested("Save").on_press(Message::AutoReply(AutoReplyMsg::Save))
            }
        };
        let mut dialog = widget::dialog()
            .title(title)
            .control(controls)
            .primary_action(save)
            .secondary_action(cancel);
        if let Some(why) = form.error.as_deref() {
            dialog = dialog.body(why);
        }
        Some(dialog.into())
    }
}

#[cfg(test)]
#[path = "vacation_tests.rs"]
mod tests;
