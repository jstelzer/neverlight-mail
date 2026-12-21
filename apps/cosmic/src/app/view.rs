//! The main window (panes, status bar, file drop target) and the dialog over
//! it (delete account, setup, the list of keys, compose).

use cosmic::Element;
use cosmic::iced::Length;
use cosmic::widget;
use cosmic::widget::pane_grid;

use crate::dnd_models::DraggedFiles;

use super::*;

impl AppModel {
    /// The main window, for `Application::view`.
    pub(super) fn main_view(&self) -> Element<'_, Message> {
        let main_content = widget::PaneGrid::new(&self.panes, |_pane, kind, _is_maximized| {
            let body: Element<'_, Message> = match kind {
                PaneKind::Sidebar => crate::ui::sidebar::view(
                    &self.accounts,
                    self.active_account,
                    self.selected_folder,
                    self.folder_drag_target,
                    &self.outbox,
                    crate::ui::sidebar::DiagnosticsState {
                        collapsed: self.diagnostics_collapsed,
                        phase: self.phase,
                        selected_folder_evicted: self.selected_folder_evicted,
                        stale_apply_drop_count: self.stale_apply_drop_count,
                        toc_drift_count: self.toc_drift_count,
                        postcondition_failure_count: self.postcondition_failure_count,
                        refresh_stuck_count: self.refresh_stuck_count,
                        reconnect_count: self.reconnect_count,
                        error_surface: self.error_surface.as_ref(),
                        accounts: &self.accounts,
                        last_sync_at: self.last_sync_at,
                        last_refresh_at: self.last_refresh_at,
                        refresh_in_flight: self.refresh_gate.running().is_some(),
                    },
                ),
                PaneKind::MessageList => match self.outbox.open() {
                    Some(account_id) => {
                        crate::ui::outbox_list::view(account_id, self.outbox.items(account_id))
                    }
                    None => {
                        crate::ui::message_list::view(crate::ui::message_list::MessageListState {
                            threads: &self.threads,
                            selected: self.selected_thread,
                            list_end: &self.list_end,
                            search: self.search_list(),
                        })
                    }
                },
                PaneKind::MessageView => {
                    let selected = self
                        .selected_thread
                        .and_then(|i| self.threads.get(i).map(|t| (i, t)));
                    let account = self.active_account.and_then(|i| self.accounts.get(i));
                    crate::ui::message_view::view(
                        crate::ui::message_view::Masked {
                            account_id: account.map_or("", |a| a.config.id.as_str()),
                            list: account.map_or(&[], |a| a.masked.list()),
                        },
                        crate::ui::message_view::Trust {
                            senders: &self.prefs.trusted_senders,
                            inline: &self.inline,
                        },
                        // The card's remote line is for the window; the
                        // dialog has its own banner.
                        self.original
                            .as_ref()
                            .filter(|s| !s.in_dialog())
                            .map(|s| (s.email_id.as_str(), s.remote)),
                        (self.preview_selectable, self.folder_kind()),
                        selected,
                        (
                            &self.conversation,
                            &self.conversation_editors,
                            self.active_conversation_id.as_deref(),
                        ),
                    )
                }
            };
            pane_grid::Content::new(body)
        })
        .on_resize(10.0, Message::PaneResized)
        .width(Length::Fill)
        .height(Length::Fill);

        let status_bar = widget::container(widget::text::caption(&self.status_message))
            .padding([4, 8])
            .width(Length::Fill);

        let content: Element<'_, Message> = widget::Column::new()
            .push(main_content)
            .push(status_bar)
            .height(Length::Fill)
            .into();

        // WARNING: keep this in view(), never dialog(): dialog overlays don't register
        // drag_destinations with the compositor, so drops there silently snap back.
        let files_drop = widget::dnd_destination::dnd_destination_for_data::<DraggedFiles, _>(
            content,
            |data, _action| match data {
                Some(files) => Message::ComposeFilesDropped(files),
                None => Message::Noop,
            },
        );
        // Portal file transfer exists only where the XDG portal does (Linux).
        #[cfg(target_os = "linux")]
        let files_drop = files_drop.on_file_transfer(Message::ComposeFileTransfer);
        files_drop
            .on_enter(|_x, _y, _mimes| Message::ComposeDragEnter)
            .on_leave(|| Message::ComposeDragLeave)
            .into()
    }

    /// The dialog shown over the window, if any, for `Application::dialog`.
    pub(super) fn dialog_view(&self) -> Option<Element<'_, Message>> {
        if let Some(account_id) = &self.confirm_delete_account_id {
            let label = self
                .accounts
                .iter()
                .find(|a| &a.config.id == account_id)
                .map(|a| a.config.label.clone())
                .unwrap_or_else(|| account_id.clone());
            let dialog = widget::dialog()
                .title("Delete Account")
                .body(format!(
                    "Delete account \"{}\"? This removes local cache and saved credentials.",
                    label
                ))
                .primary_action(
                    widget::button::destructive("Delete").on_press(Message::ConfirmDeleteAccount),
                )
                .secondary_action(
                    widget::button::standard("Cancel").on_press(Message::CancelDeleteAccount),
                );
            return Some(dialog.into());
        }
        if self.setup_model.is_some() {
            return Some(self.setup_dialog());
        }
        if let Some(dialog) = self.settings_view() {
            return Some(dialog);
        }
        if let Some(dialog) = &self.rules.dialog {
            return Some(crate::ui::rules::dialog(&self.rules, dialog, |id| {
                self.accounts
                    .iter()
                    .find(|a| a.config.id == id)
                    .map(|a| a.config.label.clone())
                    .unwrap_or_else(|| id.to_owned())
            }));
        }
        if let Some(dialog) = self.auto_reply_dialog() {
            return Some(dialog);
        }
        if let Some(dialog) = self.masked_email_dialog() {
            return Some(dialog);
        }
        if let Some(dialog) = self.folder_dialog_view() {
            return Some(dialog);
        }
        if let Some(dialog) = self.contacts_book_dialog() {
            return Some(dialog);
        }
        if let Some(showing) = &self.original
            && let crate::app::original::Place::Dialog { page, links } = &showing.place
        {
            return Some(crate::ui::original::view(
                crate::ui::original::DialogState {
                    subject: &showing.subject,
                    remote: showing.remote,
                    page: page.as_ref(),
                    links,
                },
            ));
        }
        if self.key_help == KeyHelp::Shown && !self.compose_phase.is_open() {
            return Some(key_help_dialog());
        }
        if self.compose_phase.is_open() {
            return Some(crate::ui::compose_dialog::view(
                crate::ui::compose_dialog::ComposeViewState {
                    mode: &self.compose_mode,
                    account_labels: &self.compose_account_labels,
                    selected_account: self.compose_account,
                    from_addresses: &self.compose_cached_from,
                    from_selected: self.compose_from,
                    to: &self.compose_to,
                    cc: self.compose_draft.cc(),
                    bcc: self.compose_draft.bcc(),
                    suggestions: &self.compose_suggestions,
                    subject: &self.compose_subject,
                    body: &self.compose_body,
                    attachments: &self.compose_attachments,
                    error: self.compose_error.as_deref(),
                    is_sending: self.compose_phase == ComposePhase::Sending,
                    drag_hover: self.compose_drag_hover,
                },
            ));
        }
        None
    }
}

/// The list of keys (`?`, #12).
fn key_help_dialog<'a>() -> Element<'a, Message> {
    let mut keys = widget::Column::new().spacing(4);
    for (key, action) in super::subscriptions::KEYS {
        keys = keys.push(
            widget::Row::new()
                .spacing(12)
                .push(widget::text::body(*key).width(Length::Fixed(110.0)))
                .push(widget::text::body(*action)),
        );
    }
    keys = keys
        .push(widget::space().height(8))
        .push(widget::text::heading("Search"));
    for (operator, finds) in super::search::OPERATORS {
        keys = keys.push(
            widget::Row::new()
                .spacing(12)
                .push(widget::text::body(*operator).width(Length::Fixed(190.0)))
                .push(widget::text::body(*finds)),
        );
    }
    widget::dialog()
        .title("Keys")
        .control(keys)
        .primary_action(widget::button::standard("Close").on_press(Message::ToggleKeyHelp))
        .into()
}
