use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use neverlight_mail_core::drafts::RespondsTo;
use neverlight_mail_core::reply::{self, Own, ReplyScope};

use crate::compose::{self, Attachments, ComposeField, ComposeMode, ComposeState, ComposeStep};

use super::{App, AppEvent};

impl App {
    pub(super) fn start_compose(&mut self, mode: ComposeMode) {
        let mut state = ComposeState::default();
        match mode {
            ComposeMode::New => {}
            ComposeMode::Reply(scope) => {
                if let Some((msg, body)) = self.reply_target() {
                    state.account_id = Some(msg.account_id.clone());
                    let own = Own {
                        configured: self
                            .account_idx_by_id(&msg.account_id)
                            .and_then(|i| self.accounts.get(i))
                            .map_or(&[], |a| a.config.email_addresses.as_slice()),
                        identities: &[],
                    };
                    let to = reply::recipients((&msg).into(), scope, own);
                    state.to = to.to;
                    state.cc = to.cc;
                    state.subject = if msg.subject.starts_with("Re: ") {
                        msg.subject.clone()
                    } else {
                        format!("Re: {}", msg.subject)
                    };
                    state.in_reply_to = Some(msg.message_id.clone());
                    state.responds_to = Some(RespondsTo::Reply {
                        email_id: msg.email_id.clone(),
                    });
                    state.references = Some(compose::build_references(
                        msg.in_reply_to.as_deref(),
                        &msg.message_id,
                    ));
                    if let Some(body) = &body {
                        let date =
                            neverlight_mail_core::datefmt::full_date(msg.timestamp, &msg.date);
                        let quoted = compose::quote_body(body, &msg.from, &date);
                        state.body = ratatui_textarea::TextArea::new(
                            std::iter::once(String::new())
                                .chain(std::iter::once(String::new()))
                                .chain(quoted.lines().map(String::from))
                                .collect(),
                        );
                    }
                    state.active_field = ComposeField::Body;
                }
            }
            ComposeMode::Forward => {
                if let Some((msg, body)) = self.reply_target() {
                    state.account_id = Some(msg.account_id.clone());
                    state.subject = if msg.subject.starts_with("Fwd: ") {
                        msg.subject.clone()
                    } else {
                        format!("Fwd: {}", msg.subject)
                    };
                    state.responds_to = Some(RespondsTo::Forward {
                        email_id: msg.email_id.clone(),
                    });
                    if let Some(body) = &body {
                        let date =
                            neverlight_mail_core::datefmt::full_date(msg.timestamp, &msg.date);
                        let fwd = compose::forward_body(body, &msg.from, &date, &msg.subject);
                        state.body = ratatui_textarea::TextArea::new(
                            std::iter::once(String::new())
                                .chain(std::iter::once(String::new()))
                                .chain(fwd.lines().map(String::from))
                                .collect(),
                        );
                    }
                    state.attachments = self
                        .open_email()
                        .map_or_else(Vec::new, |e| e.attachments.clone());
                    state.active_field = ComposeField::To;
                }
            }
        }
        let account = state
            .account_id
            .as_deref()
            .and_then(|id| self.account_idx_by_id(id))
            .unwrap_or(self.active_account);
        if let Some(acct) = self.accounts.get(account) {
            state.account_id = Some(acct.config.id.clone());
            // The address last sent from, else the first of Send as (#152).
            state.draft.from = acct
                .senders
                .first()
                .or(acct.config.email_addresses.first())
                .cloned()
                .unwrap_or_default();
        }
        self.compose = Some(state);
        let what = match mode {
            ComposeMode::New => "Compose",
            ComposeMode::Reply(ReplyScope::Sender) => "Reply",
            ComposeMode::Reply(ReplyScope::All) => "Reply all",
            ComposeMode::Forward => "Forward",
        };
        self.status = format!("{what} — {}", super::drafts::COMPOSE_KEYS);
    }

    pub(super) fn handle_compose_key(&mut self, key: KeyEvent) -> AppEvent {
        let Some(state) = self.compose.as_mut() else {
            return AppEvent::Continue;
        };
        match &mut state.step {
            ComposeStep::Sending => return AppEvent::Continue,
            ComposeStep::Attaching(path) => {
                match key.code {
                    KeyCode::Enter => {
                        let path = std::mem::take(path);
                        state.step = ComposeStep::Editing;
                        self.spawn_attach(&path);
                    }
                    KeyCode::Esc => {
                        state.step = ComposeStep::Editing;
                        self.status = format!("Not attached — {}", super::drafts::COMPOSE_KEYS);
                    }
                    code => {
                        edit_line(path, code);
                    }
                }
                return AppEvent::Continue;
            }
            ComposeStep::ConfirmDiscard => {
                if key.code == KeyCode::Char('y') {
                    self.discard_compose();
                } else {
                    state.step = ComposeStep::Editing;
                    self.status = "Kept the draft.".into();
                }
                return AppEvent::Continue;
            }
            ComposeStep::Editing => {}
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('s') => {
                    self.spawn_send();
                    return AppEvent::Continue;
                }
                KeyCode::Char('a') => {
                    state.step = ComposeStep::Attaching(String::new());
                    self.status =
                        "Attach a file: type its path, Enter attaches, Esc cancels".into();
                    return AppEvent::Continue;
                }
                KeyCode::Char('x') => {
                    state.step = ComposeStep::ConfirmDiscard;
                    self.status = "Discard this draft? y discards, any other key keeps it".into();
                    return AppEvent::Continue;
                }
                _ => {}
            }
        }
        let field = state.active_field;
        if field.is_recipients() && self.suggestion_key(key.code) {
            return AppEvent::Continue;
        }
        let Some(state) = self.compose.as_mut() else {
            return AppEvent::Continue;
        };
        let edited = match key.code {
            KeyCode::Esc => {
                self.close_compose();
                return AppEvent::Continue;
            }
            KeyCode::Tab => {
                state.active_field = match state.active_field {
                    ComposeField::To => ComposeField::Cc,
                    ComposeField::Cc => ComposeField::Bcc,
                    ComposeField::Bcc => ComposeField::Subject,
                    ComposeField::Subject => ComposeField::Body,
                    ComposeField::Body => ComposeField::Attachments,
                    ComposeField::Attachments => ComposeField::To,
                };
                false
            }
            KeyCode::BackTab => {
                state.active_field = match state.active_field {
                    ComposeField::To => ComposeField::Attachments,
                    ComposeField::Cc => ComposeField::To,
                    ComposeField::Bcc => ComposeField::Cc,
                    ComposeField::Subject => ComposeField::Bcc,
                    ComposeField::Body => ComposeField::Subject,
                    ComposeField::Attachments => ComposeField::Body,
                };
                false
            }
            _ => match state.active_field {
                ComposeField::To => edit_line(&mut state.to, key.code),
                ComposeField::Cc => edit_line(&mut state.cc, key.code),
                ComposeField::Bcc => edit_line(&mut state.bcc, key.code),
                ComposeField::Subject => edit_line(&mut state.subject, key.code),
                // The textarea says whether the key changed the text.
                ComposeField::Body => state.body.input(key),
                ComposeField::Attachments => edit_attachments(state, key.code),
            },
        };
        if edited {
            self.draft_edited();
        }
        // Look up what's typed in To, Cc or Bcc; leaving one hides its list.
        let now = self.compose.as_ref().map(|s| s.active_field);
        if (edited || now != Some(field)) && field.is_recipients() {
            match now == Some(field) {
                true => self.spawn_suggest(field),
                false => self.hide_suggestions(),
            }
        }
        AppEvent::Continue
    }
}

/// Left/Right pick an attachment; Delete or Backspace removes it. Returns
/// whether the list changed.
fn edit_attachments(state: &mut ComposeState, code: KeyCode) -> bool {
    let last = state.attachments.len().saturating_sub(1);
    let at = state.selected_attachment.min(last);
    match code {
        KeyCode::Left => state.selected_attachment = at.saturating_sub(1),
        KeyCode::Right => state.selected_attachment = (at + 1).min(last),
        KeyCode::Delete | KeyCode::Backspace if at < state.attachments.len() => {
            state.attachments.remove(at);
            state.selected_attachment = at.min(state.attachments.len().saturating_sub(1));
            state.draft.attachments = Attachments::Changed;
            return true;
        }
        _ => {}
    }
    false
}

/// Apply a key to a one-line field. Returns whether it changed.
fn edit_line(line: &mut String, code: KeyCode) -> bool {
    match code {
        KeyCode::Backspace => line.pop().is_some(),
        KeyCode::Char(c) => {
            line.push(c);
            true
        }
        _ => false,
    }
}
