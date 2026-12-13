use cosmic::Element;
use cosmic::iced::Length;
use cosmic::widget;
use neverlight_mail_core::contacts;

use crate::app::{
    AccountState, AutoReplyMsg, AutoReplyState, ConnectionState, ContactsMsg, ErrorSurface,
    MailboxIdentity, MaskedMsg, Message, Outbox, OutboxMsg, Phase, ThreadIdentity,
};
use crate::dnd_models::DraggedThread;
use neverlight_mail_core::policy::Urgency;

pub struct DiagnosticsState<'a> {
    pub collapsed: bool,
    pub phase: Phase,
    pub selected_folder_evicted: bool,
    pub stale_apply_drop_count: u64,
    pub toc_drift_count: u64,
    pub postcondition_failure_count: u64,
    pub refresh_stuck_count: u64,
    pub reconnect_count: u64,
    pub error_surface: Option<&'a ErrorSurface>,
    pub accounts: &'a [AccountState],
    pub last_sync_at: Option<std::time::Instant>,
    pub last_refresh_at: Option<std::time::Instant>,
    pub refresh_in_flight: bool,
}

/// Render the folder sidebar with multi-account sections.
pub fn view<'a>(
    accounts: &'a [AccountState],
    active_account: Option<usize>,
    selected_folder: Option<usize>,
    drag_target: Option<usize>,
    outbox: &'a Outbox,
    diagnostics: DiagnosticsState<'a>,
) -> Element<'a, Message> {
    let mut col = widget::Column::new().spacing(4).padding(8);

    col = col.push(
        widget::button::suggested("Compose")
            .on_press(Message::ComposeNew)
            .width(Length::Fill),
    );
    col = col.push(widget::space().height(8));

    if accounts.is_empty() {
        col = col.push(widget::text::body("No accounts configured"));
        col = col.push(
            widget::button::standard("Add Account")
                .on_press(Message::AccountAdd)
                .width(Length::Fill),
        );
    } else {
        // Track a global folder index offset for drag targets
        let mut global_folder_offset: usize = 0;

        for (acct_idx, acct) in accounts.iter().enumerate() {
            let is_active_account = active_account == Some(acct_idx);

            // Account header row: collapse toggle + label + status + edit/remove
            let collapse_icon = if acct.collapsed { "▶" } else { "▼" };
            let status_icon = match &acct.conn_state {
                ConnectionState::Connected => "●",
                ConnectionState::Connecting | ConnectionState::Syncing => "◌",
                ConnectionState::Error(_) => "✖",
                ConnectionState::Disconnected => "○",
            };

            let header_label = format!("{} {} {}", collapse_icon, acct.config.label, status_icon);

            let aid_edit = acct.config.id.clone();
            let aid_remove = acct.config.id.clone();
            let aid_reply = acct.config.id.clone();
            let aid_masked = acct.config.id.clone();
            let aid_contacts = acct.config.id.clone();

            let header_row = widget::Row::new()
                .spacing(2)
                .align_y(cosmic::iced::Alignment::Center)
                .push(
                    widget::button::text(header_label)
                        .on_press(Message::ToggleAccountCollapse(acct_idx))
                        .width(Length::Fill),
                )
                .push_maybe(
                    // Only where the server offers one (#178).
                    matches!(acct.auto_reply, AutoReplyState::Known(_)).then(|| {
                        widget::button::icon(widget::icon::from_name("mail-replied-symbolic"))
                            .on_press(Message::AutoReply(AutoReplyMsg::Open(aid_reply.clone())))
                            .padding(4)
                            .class(cosmic::theme::Button::Text)
                            .tooltip("Auto-reply")
                    }),
                )
                .push_maybe(
                    // Its masked addresses, or the sign-in that may get them (#177).
                    acct.masked.shown().then(|| {
                        widget::button::icon(widget::icon::from_name("security-high-symbolic"))
                            .on_press(Message::MaskedEmail(MaskedMsg::Open(aid_masked, None)))
                            .padding(4)
                            .class(cosmic::theme::Button::Text)
                            .tooltip("Masked Email")
                    }),
                )
                .push_maybe(
                    // Its address books, where the server offers contacts (#179).
                    acct.client
                        .as_ref()
                        .is_some_and(contacts::offered)
                        .then(|| {
                            widget::button::icon(widget::icon::from_name(
                                "x-office-address-book-symbolic",
                            ))
                            .on_press(Message::Contacts(ContactsMsg::OpenBook(aid_contacts)))
                            .padding(4)
                            .class(cosmic::theme::Button::Text)
                            .tooltip("Contacts")
                        }),
                )
                .push(
                    widget::button::icon(widget::icon::from_name("document-properties-symbolic"))
                        .on_press(Message::AccountEdit(aid_edit))
                        .padding(4)
                        .class(cosmic::theme::Button::Text),
                )
                .push(
                    widget::button::icon(widget::icon::from_name("edit-delete-symbolic"))
                        .on_press(Message::RequestDeleteAccount(aid_remove))
                        .padding(4)
                        .class(cosmic::theme::Button::Text),
                );

            col = col.push(header_row);

            // While its auto-reply is on, say so; it opens the dialog.
            if let Some(what) = acct.auto_reply.summary() {
                col = col.push(
                    widget::button::custom(
                        widget::container(widget::text::caption(format!("  Auto-reply {what}")))
                            .padding([2, 8]),
                    )
                    .on_press(Message::AutoReply(AutoReplyMsg::Open(aid_reply)))
                    .class(cosmic::theme::Button::Text)
                    .width(Length::Fill),
                );
            }

            // Show connection error inline if present
            if let ConnectionState::Error(ref e) = acct.conn_state {
                let short_err = truncate(e, 40);
                let aid = acct.config.id.clone();
                col = col.push(
                    widget::button::custom(
                        widget::container(widget::text::caption(format!("  {short_err} (retry)")))
                            .padding([2, 8]),
                    )
                    .on_press(Message::ForceReconnect(aid))
                    .class(cosmic::theme::Button::Text)
                    .width(Length::Fill),
                );
            }

            // Folder list (when not collapsed)
            if !acct.collapsed {
                if acct.folders.is_empty() {
                    match &acct.conn_state {
                        ConnectionState::Connecting | ConnectionState::Syncing => {
                            col = col.push(widget::text::caption("  Loading..."));
                        }
                        _ => {
                            col = col.push(widget::text::caption("  No folders"));
                        }
                    }
                } else {
                    let depths = neverlight_mail_core::mailbox::folder_depths(&acct.folders);
                    for (folder_idx, folder) in acct.folders.iter().enumerate() {
                        let global_idx = global_folder_offset + folder_idx;
                        // Children sit under their parent, indented by depth.
                        let indent = "    ".repeat(depths[folder_idx]);
                        let label = if folder.unread_count > 0 {
                            format!("  {indent}{} ({})", folder.name, folder.unread_count)
                        } else {
                            format!("  {indent}{}", folder.name)
                        };

                        let is_selected = is_active_account && selected_folder == Some(folder_idx);
                        let is_drag_target = drag_target == Some(global_idx);

                        let ai = acct_idx;
                        let fi = folder_idx;
                        let mut folder_col = widget::Column::new().spacing(0);

                        let mut btn = widget::button::text(label)
                            .on_press(Message::SelectFolder(ai, fi))
                            .width(Length::Fill);

                        if is_selected || is_drag_target {
                            btn = btn.class(cosmic::theme::Button::Suggested);
                        }

                        let mailbox_id = folder.mailbox_id.clone();
                        let dest_account_id = acct.config.id.clone();
                        let dest = widget::dnd_destination::dnd_destination_for_data::<
                            DraggedThread,
                            _,
                        >(btn, move |data, _action| match data {
                            Some(msg) => Message::DragThreadToFolder {
                                thread: ThreadIdentity {
                                    account_id: msg.source_account_id.clone(),
                                    mailbox_id: msg.source_mailbox_id.clone(),
                                    thread_id: msg.thread_id.clone(),
                                },
                                source: MailboxIdentity {
                                    account_id: msg.source_account_id,
                                    mailbox_id: msg.source_mailbox_id,
                                },
                                dest: MailboxIdentity {
                                    account_id: dest_account_id.clone(),
                                    mailbox_id: mailbox_id.clone(),
                                },
                            },
                            None => Message::Noop,
                        })
                        .on_enter(move |_x, _y, _mimes| Message::FolderDragEnter(global_idx))
                        .on_leave(|| Message::FolderDragLeave);

                        folder_col = folder_col.push(dest);

                        col = col.push(folder_col);
                    }
                }
                // While anything waits or failed (#11).
                let waiting = outbox.items(&acct.config.id);
                if !waiting.is_empty() {
                    let label = crate::ui::outbox_list::sidebar_label(waiting);
                    let mut btn = widget::button::text(label)
                        .on_press(Message::Outbox(OutboxMsg::Open(acct.config.id.clone())))
                        .width(Length::Fill);
                    if outbox.open() == Some(acct.config.id.as_str()) {
                        btn = btn.class(cosmic::theme::Button::Suggested);
                    }
                    col = col.push(btn);
                }
            }

            global_folder_offset += acct.folders.len();

            // Separator between accounts
            if acct_idx < accounts.len() - 1 {
                col = col.push(widget::space().height(4));
            }
        }

        // Add Account button at the bottom
        col = col.push(widget::space().height(8));
        col = col.push(
            widget::button::standard("+ Add Account")
                .on_press(Message::AccountAdd)
                .width(Length::Fill),
        );
    }

    let scrollable_folders = widget::scrollable(col).height(Length::Fill);

    let status_pill = status_pill_view(accounts, active_account);
    let diagnostics_panel = diagnostics_view(diagnostics);

    widget::Column::new()
        .push(scrollable_folders)
        .push(status_pill)
        .push(diagnostics_panel)
        .height(Length::Fill)
        .into()
}

fn status_pill_view<'a>(
    accounts: &'a [AccountState],
    active_account: Option<usize>,
) -> Element<'a, Message> {
    // Pick the account to reflect: active account, or first account, or none
    let acct = active_account
        .and_then(|i| accounts.get(i))
        .or_else(|| accounts.first());

    let Some(acct) = acct else {
        return widget::text::caption("No accounts").into();
    };

    let label = match &acct.conn_state {
        ConnectionState::Connected => format!("● {}", acct.config.label),
        ConnectionState::Connecting => format!("◌ {}  Connecting...", acct.config.label),
        ConnectionState::Syncing => format!("◌ {}  Syncing...", acct.config.label),
        ConnectionState::Error(msg) => {
            format!("✖ {}  {}", acct.config.label, truncate(msg, 30))
        }
        ConnectionState::Disconnected => format!("○ {}  Disconnected", acct.config.label),
    };

    let pill = widget::container(widget::text::caption(label)).padding([6, 8]);

    let action = match &acct.conn_state {
        ConnectionState::Connected => Some(Message::Refresh(Urgency::Forced)),
        ConnectionState::Error(_) | ConnectionState::Disconnected => {
            Some(Message::ForceReconnect(acct.config.id.clone()))
        }
        _ => None,
    };

    if let Some(msg) = action {
        widget::button::custom(pill)
            .on_press(msg)
            .class(cosmic::theme::Button::Text)
            .width(Length::Fill)
            .into()
    } else {
        pill.width(Length::Fill).into()
    }
}

fn ago_label(instant: Option<std::time::Instant>) -> String {
    match instant {
        Some(t) => {
            let secs = t.elapsed().as_secs();
            if secs < 60 {
                format!("{}s ago", secs)
            } else {
                format!("{}m ago", secs / 60)
            }
        }
        None => "never".into(),
    }
}

fn diagnostics_view<'a>(state: DiagnosticsState<'a>) -> Element<'a, Message> {
    let toggle_label = if state.collapsed {
        "Diagnostics \u{25B6}"
    } else {
        "Diagnostics \u{25BC}"
    };

    let header = widget::button::text(toggle_label)
        .on_press(Message::ToggleDiagnostics)
        .width(Length::Fill);

    if state.collapsed {
        return widget::container(header)
            .padding([4, 8])
            .width(Length::Fill)
            .class(cosmic::style::Container::Card)
            .into();
    }

    let phase_label = match state.phase {
        Phase::Idle => "idle",
        Phase::Loading => "loading",
        Phase::Refreshing => "refreshing",
        Phase::Searching => "searching",
        Phase::Error => "error",
    };

    let mut col = widget::Column::new().spacing(2).push(header);

    // -- Connection state per account --
    for acct in state.accounts {
        let conn_label = match &acct.conn_state {
            ConnectionState::Connected => "connected".into(),
            ConnectionState::Connecting => "connecting...".into(),
            ConnectionState::Syncing => "syncing...".into(),
            ConnectionState::Disconnected => "disconnected".into(),
            ConnectionState::Error(e) => format!("error: {}", truncate(e, 30)),
        };
        let mut line = format!("{}: {}", acct.config.label, conn_label);
        if acct.reconnect_attempts > 0 {
            line.push_str(&format!(" (retry #{})", acct.reconnect_attempts));
        }
        col = col.push(widget::text::caption(line));
    }

    // -- Timing --
    let refresh_status = if state.refresh_in_flight {
        "in progress".into()
    } else {
        ago_label(state.last_refresh_at)
    };
    col = col.push(widget::text::caption(format!(
        "Last refresh: {}",
        refresh_status
    )));
    col = col.push(widget::text::caption(format!(
        "Last sync: {}",
        ago_label(state.last_sync_at)
    )));

    // -- Phase and counters --
    col = col.push(widget::text::caption(format!("Phase: {}", phase_label)));

    // Only show non-zero counters to reduce noise
    if state.stale_apply_drop_count > 0 {
        col = col.push(widget::text::caption(format!(
            "Stale drops: {}",
            state.stale_apply_drop_count
        )));
    }
    if state.toc_drift_count > 0 {
        col = col.push(widget::text::caption(format!(
            "TOC drift: {}",
            state.toc_drift_count
        )));
    }
    if state.postcondition_failure_count > 0 {
        col = col.push(widget::text::caption(format!(
            "Postcondition fails: {}",
            state.postcondition_failure_count
        )));
    }
    if state.refresh_stuck_count > 0 {
        col = col.push(widget::text::caption(format!(
            "Refreshes stuck: {}",
            state.refresh_stuck_count
        )));
    }
    if state.reconnect_count > 0 {
        col = col.push(widget::text::caption(format!(
            "Reconnects: {}",
            state.reconnect_count
        )));
    }

    if state.selected_folder_evicted {
        col = col.push(widget::text::caption("Folder selection evicted"));
    }

    if let Some(err) = state.error_surface {
        let line = match err {
            ErrorSurface::RecoverableAction(e) => {
                format!("Retryable: {}", truncate(&e.message, 56))
            }
            ErrorSurface::Status { message } => {
                format!("Status: {}", truncate(message, 56))
            }
        };
        col = col.push(widget::text::caption(line));
    }

    widget::container(col)
        .padding([4, 8])
        .width(Length::Fill)
        .class(cosmic::style::Container::Card)
        .into()
}

fn truncate(s: &str, max_len: usize) -> String {
    if s.chars().count() <= max_len {
        return s.to_string();
    }
    let mut out = String::new();
    for ch in s.chars().take(max_len.saturating_sub(3)) {
        out.push(ch);
    }
    out.push_str("...");
    out
}

#[cfg(test)]
mod tests {
    use super::truncate;

    #[test]
    fn truncate_short_string_unchanged() {
        assert_eq!(truncate("hello", 10), "hello");
    }

    #[test]
    fn truncate_exact_length_unchanged() {
        assert_eq!(truncate("hello", 5), "hello");
    }

    #[test]
    fn truncate_long_string_adds_ellipsis() {
        let result = truncate("hello world, this is long", 10);
        assert_eq!(result, "hello w...");
        assert_eq!(result.chars().count(), 10);
    }

    #[test]
    fn truncate_multibyte_utf8_does_not_panic() {
        // 10 multi-byte characters (each 3 bytes in UTF-8 = 30 bytes total)
        let s = "日本語テスト文字列です";
        assert_eq!(s.len(), 33); // byte length
        assert_eq!(s.chars().count(), 11); // char count
        let result = truncate(s, 8);
        assert_eq!(result.chars().count(), 8);
        assert_eq!(result, "日本語テス...");
    }

    #[test]
    fn truncate_mixed_ascii_and_multibyte() {
        let s = "Error: 接続に失敗しました — timeout after 30s";
        let result = truncate(s, 20);
        assert!(result.ends_with("..."));
        assert_eq!(result.chars().count(), 20);
    }
}
