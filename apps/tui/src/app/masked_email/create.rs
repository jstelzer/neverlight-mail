//! `n` in the Masked Email panel (#177): a new address for a site (as typed:
//! `example.com` or a URL, core `NewMaskedEmail::for_site`) with an optional
//! note. Made enabled, then listed and selected; the status line shows it,
//! to copy with the terminal's selection.

use crossterm::event::KeyCode;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::masked_email::{self, MaskedEmail, NewMaskedEmail};
use neverlight_mail_core::policy::Doing;

use super::{MASKED_KEYS, MaskedEmails, MaskedPanel, MaskedResult};
use crate::app::{App, AppEvent, BgResult};

/// The form's keys.
pub const NEW_KEYS: &str = "Tab site / note · Enter make it · Esc back";

/// The new address being typed.
#[derive(Debug, Default)]
pub struct NewForm {
    pub site: String,
    pub note: String,
    pub field: NewField,
    pub sending: Sending,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NewField {
    #[default]
    Site,
    Note,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sending {
    #[default]
    No,
    Yes,
}

/// What a key in the form does.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum FormKey {
    Back,
    Make,
    Edited,
}

/// `code` in `form`: switch fields, edit the one being typed, make it, or
/// go back to the list. While it's being made, only Esc does anything.
pub(super) fn form_key(form: &mut NewForm, code: KeyCode) -> FormKey {
    if code == KeyCode::Esc {
        return FormKey::Back;
    }
    if form.sending == Sending::Yes {
        return FormKey::Edited;
    }
    let line = match form.field {
        NewField::Site => &mut form.site,
        NewField::Note => &mut form.note,
    };
    match code {
        KeyCode::Enter => return FormKey::Make,
        KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => {
            form.field = match form.field {
                NewField::Site => NewField::Note,
                NewField::Note => NewField::Site,
            };
        }
        KeyCode::Backspace => {
            line.pop();
        }
        KeyCode::Char(c) => line.push(c),
        _ => {}
    }
    FormKey::Edited
}

impl App {
    pub(super) fn handle_new_masked_key(&mut self, code: KeyCode) -> AppEvent {
        let Some(MaskedPanel::List(panel)) = self.masked_panel.as_mut() else {
            return AppEvent::Continue;
        };
        let Some(form) = panel.new.as_mut() else {
            return AppEvent::Continue;
        };
        match form_key(form, code) {
            FormKey::Back => {
                panel.new = None;
                self.status = MASKED_KEYS.into();
            }
            FormKey::Edited => {}
            FormKey::Make => self.spawn_create_masked_email(),
        }
        AppEvent::Continue
    }

    fn spawn_create_masked_email(&mut self) {
        let Some(MaskedPanel::List(panel)) = self.masked_panel.as_mut() else {
            return;
        };
        let account_idx = panel.account_idx;
        let Some(form) = panel.new.as_mut() else {
            return;
        };
        let new = match NewMaskedEmail::for_site(&form.site, &form.note) {
            Ok(new) => new,
            Err(why) => {
                self.status = why.to_string();
                return;
            }
        };
        let Some(client) = self.accounts[account_idx].client.clone() else {
            self.status = format!(
                "{} isn't connected",
                self.accounts[account_idx].config.label
            );
            return;
        };
        form.sending = Sending::Yes;
        self.status = "Making a masked address…".into();
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let (result, failure) = match masked_email::create(&client, &new).await {
                Ok(made) => (Ok(made), None),
                Err(masked_email::MaskedEmailError::Server(e)) => {
                    let failure = Failure::from(e);
                    (Err(failure.to_string()), Some(failure))
                }
                Err(refused) => (Err(refused.to_string()), None),
            };
            let _ = tx.send(BgResult::MaskedEmail(MaskedResult::Created {
                account_idx,
                result,
                failure,
            }));
        });
    }

    /// A new address: listed, selected, cached, and shown on the status
    /// line. The form closes; on a failure it stays, to try again.
    pub(super) fn masked_email_created(
        &mut self,
        account_idx: usize,
        result: Result<MaskedEmail, String>,
        failure: Option<Failure>,
    ) {
        let panel = match self.masked_panel.as_mut() {
            Some(MaskedPanel::List(panel)) if panel.account_idx == account_idx => Some(panel),
            _ => None,
        };
        let made = match result {
            Ok(made) => made,
            Err(why) => {
                if let Some(form) = panel.and_then(|p| p.new.as_mut()) {
                    form.sending = Sending::No;
                }
                self.status = format!("Couldn't make it: {why}");
                if let Some(failure) = failure {
                    self.handle_failure(account_idx, &failure, Doing::Action);
                }
                return;
            }
        };
        if let Some(panel) = panel {
            panel.new = None;
            panel.selected = Some(made.id.clone());
        }
        let site = made.site().unwrap_or("no site given").to_owned();
        self.status = format!("Made {} for {site}", made.email);
        let Some(acct) = self.accounts.get_mut(account_idx) else {
            return;
        };
        match &mut acct.masked {
            MaskedEmails::Known(list) => list.push(made),
            other => *other = MaskedEmails::Known(vec![made]),
        }
        self.cache_masked_emails(account_idx);
    }
}
