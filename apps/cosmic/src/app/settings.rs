//! COSMIC's own settings (#325): the dialog from the sidebar's Settings
//! button. The choices are this client's alone (`cosmic.json`, core's
//! `ClientPrefs`); the TUI and the Mac keep their own.

use cosmic::Element;
use cosmic::app::Task;
use cosmic::widget;
use neverlight_mail_core::config::Client;
use neverlight_mail_core::models::ThreadSummary;
use neverlight_mail_core::policy::{MarkRead, Notify};
use std::time::Duration;

use super::{AppModel, Message};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsDialog {
    #[default]
    Hidden,
    Shown,
}

#[derive(Debug, Clone)]
pub enum SettingsMsg {
    Open,
    Close,
    MarkRead(MarkRead),
    Notify(Notify),
}

impl AppModel {
    pub(super) fn handle_settings(&mut self, message: SettingsMsg) -> Task<Message> {
        match message {
            SettingsMsg::Open => self.settings_dialog = SettingsDialog::Shown,
            SettingsMsg::Close => self.settings_dialog = SettingsDialog::Hidden,
            SettingsMsg::MarkRead(choice) => {
                self.prefs.mark_read = choice;
                self.save_prefs(format!(
                    "Mark opened conversations read: {}",
                    choice.label()
                ));
            }
            SettingsMsg::Notify(choice) => {
                self.prefs.notify = choice;
                let state = match choice {
                    Notify::On => "on",
                    Notify::Off => "off",
                };
                self.save_prefs(format!("New-mail notifications: {state}"));
            }
        }
        Task::none()
    }

    /// Save the choices; the status line says `done`, or that it's only for
    /// this run.
    pub(super) fn save_prefs(&mut self, done: String) {
        self.status_message = match self.prefs.save(Client::Cosmic) {
            Ok(()) => done,
            Err(e) => format!("{done} (not saved: {e})"),
        };
    }

    pub(super) fn settings_view(&self) -> Option<Element<'_, Message>> {
        if self.settings_dialog == SettingsDialog::Hidden {
            return None;
        }
        let mut choices = widget::Column::new()
            .spacing(8)
            .push(widget::text::heading("Mark opened conversations read"));
        for choice in MarkRead::ALL {
            choices = choices.push(widget::radio(
                widget::text::body(choice.label()),
                choice,
                Some(self.prefs.mark_read),
                |c| Message::Settings(SettingsMsg::MarkRead(c)),
            ));
        }
        choices = choices
            .push(widget::text::heading("Notifications"))
            .push(
                widget::toggler(self.prefs.notify == Notify::On)
                    .label("Notify when new mail arrives".to_string())
                    .on_toggle(|on| {
                        let choice = if on { Notify::On } else { Notify::Off };
                        Message::Settings(SettingsMsg::Notify(choice))
                    }),
            )
            .push(widget::text::caption(
                "While the app runs. Shows the account and how many, never who or what.",
            ))
            .push(self.trusted_senders_view())
            .push(widget::text::heading("Sorting rules"))
            .push(
                widget::button::standard("Edit sorting rules…")
                    .on_press(Message::Rules(crate::app::RulesMsg::Open)),
            )
            .push(widget::text::caption(
                "One set for every account and every Neverlight Mail app, kept in your mail.",
            ));
        Some(
            widget::dialog()
                .title("Settings")
                .control(choices)
                .primary_action(
                    widget::button::standard("Close")
                        .on_press(Message::Settings(SettingsMsg::Close)),
                )
                .into(),
        )
    }
}

impl AppModel {
    /// Each account's trusted senders (#215), each with its choice.
    fn trusted_senders_view(&self) -> Element<'_, Message> {
        let mut column = widget::Column::new()
            .spacing(8)
            .push(widget::text::heading("Trusted senders"));
        let mut any = false;
        for account in &self.accounts {
            let id = account.config.id.as_str();
            let list = self.trust_list(id);
            if list.is_empty() {
                continue;
            }
            any = true;
            column = column.push(widget::text::body(account.config.label.as_str()));
            for sender in list {
                column = column.push(
                    widget::Row::new()
                        .spacing(8)
                        .align_y(cosmic::iced::Alignment::Center)
                        .push(
                            widget::text::body(sender.address.as_str())
                                .width(cosmic::iced::Length::Fill),
                        )
                        .push(crate::ui::trusted::picker(
                            id,
                            sender.address.clone(),
                            Some(sender.level),
                        )),
                );
            }
        }
        if !any {
            column = column.push(widget::text::caption(
                "None yet: a message's Trust sender choice adds its address.",
            ));
        }
        column
            .push(widget::text::caption(
                "Their messages show as the original by themselves, but only when your mail \
                 server confirms who sent them (DMARC), on a provider Neverlight Mail knows \
                 (Fastmail for now). This client's own list; changes apply at once.",
            ))
            .into()
    }
}

/// How long an opened `thread` waits before it's marked read: none if it
/// has nothing unread or the choice is never.
pub(super) fn mark_read_wait(choice: MarkRead, thread: &ThreadSummary) -> Option<Duration> {
    if thread.unread_count == 0 {
        return None;
    }
    choice.delay()
}

#[cfg(test)]
mod tests {
    use super::*;
    use neverlight_mail_core::models::MessageSummary;

    fn thread(unread: u32) -> ThreadSummary {
        let email = MessageSummary {
            account_id: "a".into(),
            email_id: "e-1".into(),
            subject: String::new(),
            from: String::new(),
            to: String::new(),
            cc: String::new(),
            date: String::new(),
            is_read: unread == 0,
            is_starred: false,
            has_attachments: false,
            thread_id: Some("t1".into()),
            mailbox_ids: vec!["mb-1".into()],
            timestamp: 0,
            message_id: String::new(),
            in_reply_to: None,
            reply_to: None,
        };
        ThreadSummary {
            unread_count: unread,
            ..ThreadSummary::single(email)
        }
    }

    #[test]
    fn an_unread_thread_waits_for_the_choice() {
        let unread = thread(2);
        assert_eq!(
            mark_read_wait(MarkRead::After5s, &unread),
            Some(Duration::from_secs(5))
        );
        assert_eq!(
            mark_read_wait(MarkRead::After10s, &unread),
            Some(Duration::from_secs(10))
        );
        assert_eq!(
            mark_read_wait(MarkRead::Immediately, &unread),
            Some(Duration::ZERO)
        );
        assert_eq!(mark_read_wait(MarkRead::Never, &unread), None);
    }

    #[test]
    fn a_read_thread_never_waits() {
        for choice in MarkRead::ALL {
            assert_eq!(mark_read_wait(choice, &thread(0)), None);
        }
    }
}
