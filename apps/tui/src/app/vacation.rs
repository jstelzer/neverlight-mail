//! The auto-reply (#178, core `vacation`): `A` opens the active account's,
//! read from the server; Tab moves between its fields, Space turns it on or
//! off, Ctrl-S saves, Esc closes without saving. Each account's is read when
//! its folders load, so the account list can say while one is on.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::policy::Doing;
use neverlight_mail_core::vacation::{
    self, AutoReply, VacationError, VacationForm, VacationResponse,
};
use ratatui_textarea::TextArea;

use super::{App, AppEvent, BgResult};

/// The panel's keys, shown in its title.
pub const PANEL_KEYS: &str = "Tab next · Space on/off · Ctrl-S save · Esc close";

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

pub enum VacationResult {
    /// Read for the account list, when the account's folders loaded.
    Checked {
        account_idx: usize,
        result: Result<Option<VacationResponse>, Failure>,
    },
    /// Read for the panel.
    Loaded {
        account_idx: usize,
        result: Result<Option<VacationResponse>, Failure>,
    },
    Saved {
        account_idx: usize,
        saved: VacationResponse,
        result: Result<(), SaveError>,
    },
}

/// Why a save didn't happen.
pub enum SaveError {
    /// Refused before sending (a window that ends before it starts, or no
    /// auto-reply on this server).
    Refused(String),
    Server(Failure),
}

pub struct VacationPanel {
    pub account_idx: usize,
    pub step: PanelStep,
}

pub enum PanelStep {
    Loading,
    Editing(Form),
    Saving(Form),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Reply,
    From,
    Back,
    Subject,
    Text,
}

/// Core's form, with the text in an editor.
pub struct Form {
    /// As read: a day left as it was keeps its time.
    was: VacationResponse,
    /// Reply, days and subject; its `text` is filled from `text` to save.
    pub fields: VacationForm,
    pub text: TextArea<'static>,
    pub field: Field,
}

impl Form {
    fn new(was: VacationResponse) -> Self {
        let fields = VacationForm::new(&was);
        Form {
            text: TextArea::new(fields.text.lines().map(String::from).collect()),
            fields,
            field: Field::Reply,
            was,
        }
    }

    /// The auto-reply the form says; a day that isn't one says so.
    fn response(&self) -> Result<VacationResponse, String> {
        let fields = VacationForm {
            text: self.text.lines().join("\n"),
            ..self.fields.clone()
        };
        fields.response(&self.was).map_err(|e| e.to_string())
    }
}

impl App {
    /// After an account's folders load: read its auto-reply for the list.
    pub(super) fn spawn_check_auto_reply(&self, account_idx: usize) {
        let Some(client) = self.accounts[account_idx].client.clone() else {
            return;
        };
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let result = vacation::get(&client).await.map_err(Failure::from);
            let _ = tx.send(BgResult::Vacation(VacationResult::Checked {
                account_idx,
                result,
            }));
        });
    }

    /// `A`: the active account's auto-reply.
    pub(super) fn open_auto_reply(&mut self) {
        let account_idx = self.active_account;
        let Some(client) = self.active().client.clone() else {
            self.status = format!("{} isn't connected", self.active().config.label);
            return;
        };
        self.vacation = Some(VacationPanel {
            account_idx,
            step: PanelStep::Loading,
        });
        self.status = "Reading the auto-reply…".into();
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let result = vacation::get(&client).await.map_err(Failure::from);
            let _ = tx.send(BgResult::Vacation(VacationResult::Loaded {
                account_idx,
                result,
            }));
        });
    }

    /// A key while the panel is open.
    pub(super) fn handle_vacation_key(&mut self, key: KeyEvent) -> AppEvent {
        let Some(panel) = self.vacation.as_mut() else {
            return AppEvent::Continue;
        };
        let PanelStep::Editing(form) = &mut panel.step else {
            // Loading or saving: only Esc, and only while loading.
            if key.code == KeyCode::Esc && matches!(panel.step, PanelStep::Loading) {
                self.vacation = None;
                self.status.clear();
            }
            return AppEvent::Continue;
        };
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            self.spawn_save_auto_reply();
            return AppEvent::Continue;
        }
        match key.code {
            KeyCode::Esc => {
                self.vacation = None;
                self.status = "Auto-reply not changed".into();
            }
            KeyCode::Tab => form.field = next(form.field),
            KeyCode::BackTab => form.field = previous(form.field),
            _ => match form.field {
                Field::Reply => {
                    if key.code == KeyCode::Char(' ') {
                        form.fields.reply = match form.fields.reply {
                            AutoReply::On => AutoReply::Off,
                            AutoReply::Off => AutoReply::On,
                        };
                    }
                }
                Field::From => edit_line(&mut form.fields.from, key.code),
                Field::Back => edit_line(&mut form.fields.back, key.code),
                Field::Subject => edit_line(&mut form.fields.subject, key.code),
                Field::Text => {
                    form.text.input(key);
                }
            },
        }
        AppEvent::Continue
    }

    fn spawn_save_auto_reply(&mut self) {
        let Some(panel) = self.vacation.as_mut() else {
            return;
        };
        let account_idx = panel.account_idx;
        let PanelStep::Editing(form) = std::mem::replace(&mut panel.step, PanelStep::Loading)
        else {
            return;
        };
        let saved = match form.response() {
            Ok(saved) => saved,
            Err(why) => {
                panel.step = PanelStep::Editing(form);
                self.status = why;
                return;
            }
        };
        let Some(client) = self.accounts[account_idx].client.clone() else {
            panel.step = PanelStep::Editing(form);
            self.status = format!(
                "{} isn't connected",
                self.accounts[account_idx].config.label
            );
            return;
        };
        panel.step = PanelStep::Saving(form);
        self.status = "Saving the auto-reply…".into();
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let result = vacation::set(&client, &saved).await.map_err(|e| match e {
                VacationError::Server(e) => SaveError::Server(Failure::from(e)),
                refused => SaveError::Refused(refused.to_string()),
            });
            let _ = tx.send(BgResult::Vacation(VacationResult::Saved {
                account_idx,
                saved,
                result,
            }));
        });
    }

    pub(super) fn apply_vacation(&mut self, result: VacationResult) {
        match result {
            VacationResult::Checked {
                account_idx,
                result,
            } => match result {
                Ok(found) => self.note_auto_reply(account_idx, found),
                // Only the list's notice is missing; nothing to retry here.
                Err(e) => log::warn!("Reading the auto-reply failed: {e}"),
            },
            VacationResult::Loaded {
                account_idx,
                result,
            } => {
                let loading = self.vacation.as_ref().is_some_and(|p| {
                    p.account_idx == account_idx && matches!(p.step, PanelStep::Loading)
                });
                if !loading {
                    return; // closed, or reopened for another account
                }
                match result {
                    Ok(Some(found)) => {
                        self.note_auto_reply(account_idx, Some(found.clone()));
                        self.vacation = Some(VacationPanel {
                            account_idx,
                            step: PanelStep::Editing(Form::new(found)),
                        });
                        self.status = PANEL_KEYS.into();
                    }
                    Ok(None) => {
                        self.note_auto_reply(account_idx, None);
                        self.vacation = None;
                        self.status = format!(
                            "{} has no auto-reply here (its server, or its sign-in, doesn't offer one)",
                            self.accounts[account_idx].config.label
                        );
                    }
                    Err(e) => {
                        self.vacation = None;
                        self.status = format!("Couldn't read the auto-reply: {e}");
                        self.handle_failure(account_idx, &e, Doing::Action);
                    }
                }
            }
            VacationResult::Saved {
                account_idx,
                saved,
                result,
            } => {
                let Some(panel) = self.vacation.as_mut() else {
                    return;
                };
                let PanelStep::Saving(form) =
                    std::mem::replace(&mut panel.step, PanelStep::Loading)
                else {
                    return;
                };
                match result {
                    Ok(()) => {
                        self.status = match saved.summary() {
                            None => "Auto-reply off".into(),
                            Some(what) => format!("Auto-reply saved: {what}"),
                        };
                        self.note_auto_reply(account_idx, Some(saved));
                        self.vacation = None;
                    }
                    Err(SaveError::Refused(why)) => {
                        panel.step = PanelStep::Editing(form);
                        self.status = why;
                    }
                    Err(SaveError::Server(e)) => {
                        panel.step = PanelStep::Editing(form);
                        self.status = format!("Couldn't save the auto-reply: {e}");
                        self.handle_failure(account_idx, &e, Doing::Action);
                    }
                }
            }
        }
    }

    fn note_auto_reply(&mut self, account_idx: usize, found: Option<VacationResponse>) {
        let Some(acct) = self.accounts.get_mut(account_idx) else {
            return;
        };
        acct.auto_reply = match found {
            Some(v) => AutoReplyState::Known(v),
            None => AutoReplyState::NotOffered,
        };
    }
}

fn next(field: Field) -> Field {
    match field {
        Field::Reply => Field::From,
        Field::From => Field::Back,
        Field::Back => Field::Subject,
        Field::Subject => Field::Text,
        Field::Text => Field::Reply,
    }
}

fn previous(field: Field) -> Field {
    match field {
        Field::Reply => Field::Text,
        Field::From => Field::Reply,
        Field::Back => Field::From,
        Field::Subject => Field::Back,
        Field::Text => Field::Subject,
    }
}

fn edit_line(line: &mut String, code: KeyCode) {
    match code {
        KeyCode::Backspace => {
            line.pop();
        }
        KeyCode::Char(c) => line.push(c),
        _ => {}
    }
}

#[cfg(test)]
#[path = "vacation_tests.rs"]
mod tests;
