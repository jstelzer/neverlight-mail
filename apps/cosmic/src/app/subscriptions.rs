//! What the app listens to: keyboard shortcuts, each account's push stream,
//! history sync for accounts that opt in, and the periodic refresh.

use cosmic::iced::keyboard;
use cosmic::iced::{Event, Subscription};

use neverlight_mail_core::config::HistorySync;
use neverlight_mail_core::policy::Urgency;
use neverlight_mail_core::reply::ReplyScope;

use super::*;

/// Subscription data identified by `id` alone; the payload isn't hashable.
struct Keyed<T> {
    id: String,
    payload: T,
}

impl<T> std::hash::Hash for Keyed<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

/// Emits `Refresh` every 5 minutes: the full-sync fallback behind push.
fn periodic_refresh_stream() -> impl futures::Stream<Item = Message> {
    cosmic::iced::stream::channel(1, async move |mut output| {
        use futures::SinkExt;
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(5 * 60));
        interval.tick().await; // skip immediate first tick
        loop {
            interval.tick().await;
            let _ = output.send(Message::Refresh(Urgency::Routine)).await;
        }
    })
}

/// The keys and what they do, as in the TUI (#12); `?` shows this list.
pub(crate) const KEYS: &[(&str, &str)] = &[
    ("j / ↓, k / ↑", "Next / previous conversation"),
    ("Enter", "Open it"),
    ("a", "Archive"),
    ("d", "Delete (to Trash)"),
    ("s", "Star / unstar"),
    ("R", "Mark read / unread"),
    ("c", "New message"),
    ("r", "Reply"),
    ("g", "Reply all"),
    ("f", "Forward"),
    ("O", "Show the original (its HTML)"),
    ("L", "Load remote content in the original"),
    ("/", "Search the cache as you type; Enter asks the server"),
    ("Esc", "Close the original or this list, clear search"),
    ("F5", "Refresh"),
    ("?", "These keys"),
];

/// What a key does outside text entry. Keys with Ctrl, Alt or Super held
/// are left to the system and the toolkit.
fn shortcut(key: &keyboard::Key, modifiers: keyboard::Modifiers) -> Option<Message> {
    use keyboard::key::Named;
    match key {
        keyboard::Key::Named(Named::ArrowDown) => Some(Message::SelectionDown),
        keyboard::Key::Named(Named::ArrowUp) => Some(Message::SelectionUp),
        keyboard::Key::Named(Named::Enter) => Some(Message::ActivateSelection),
        keyboard::Key::Named(Named::Escape) => Some(Message::SearchClear),
        keyboard::Key::Named(Named::F5) => Some(Message::Refresh(Urgency::Forced)),
        keyboard::Key::Character(c)
            if !(modifiers.control() || modifiers.alt() || modifiers.logo()) =>
        {
            match c.as_str() {
                "j" => Some(Message::SelectionDown),
                "k" => Some(Message::SelectionUp),
                "a" => Some(Message::Triage(Triage::Archive)),
                "d" => Some(Message::Triage(Triage::Delete)),
                "s" => Some(Message::Triage(Triage::Star)),
                "R" => Some(Message::Triage(Triage::Read)),
                "c" => Some(Message::ComposeNew),
                "r" => Some(Message::ComposeReply(ReplyScope::Sender)),
                "g" => Some(Message::ComposeReply(ReplyScope::All)),
                "f" => Some(Message::ComposeForward),
                "O" => Some(Message::Original(OriginalMsg::ShowActive)),
                "L" => Some(Message::Original(OriginalMsg::LoadRemote)),
                "/" => Some(Message::SearchActivate),
                "?" => Some(Message::ToggleKeyHelp),
                _ => None,
            }
        }
        _ => None,
    }
}

impl AppModel {
    /// The subscriptions, for `Application::subscription`.
    pub(super) fn subscriptions(&self) -> Subscription<Message> {
        let mut subs = Vec::new();

        if self.search_phase.is_focused() {
            // When search input has focus, only intercept Escape.
            subs.push(cosmic::iced::event::listen_raw(|event, status, _| {
                if cosmic::iced::event::Status::Ignored != status {
                    return None;
                }
                match event {
                    Event::Keyboard(keyboard::Event::KeyPressed {
                        key: keyboard::Key::Named(keyboard::key::Named::Escape),
                        ..
                    }) => Some(Message::SearchClear),
                    _ => None,
                }
            }));
        } else {
            // Full keyboard shortcuts when not typing in search
            subs.push(cosmic::iced::event::listen_raw(|event, status, _| {
                if cosmic::iced::event::Status::Ignored != status {
                    return None;
                }
                match event {
                    Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                        shortcut(&key, modifiers)
                    }
                    _ => None,
                }
            }));
        }

        // Per-account EventSource push streams
        for (i, acct) in self.accounts.iter().enumerate() {
            if let Some(client) = &acct.client
                && acct.push == PushMode::Listening
            {
                let client = client.clone();
                let account_id = acct.config.id.clone();
                subs.push(Subscription::run_with(
                    Keyed {
                        id: format!("push-watch-{}", i),
                        payload: (client, account_id),
                    },
                    |k| watch::push_watch_stream(k.payload.0.clone(), k.payload.1.clone()),
                ));
            }
        }

        // History sync, for accounts that opt in
        for acct in &self.accounts {
            let HistorySync::On { max_per_mailbox } = acct.config.history_sync else {
                continue;
            };
            let (Some(client), Some(cache)) = (&acct.client, &self.cache) else {
                continue;
            };
            if acct.folders.is_empty() {
                continue;
            }
            subs.push(Subscription::run_with(
                Keyed {
                    id: format!("history-sync-{}", acct.config.id),
                    payload: (
                        client.clone(),
                        cache.clone(),
                        acct.config.id.clone(),
                        neverlight_mail_core::backfill::backfill_order(&acct.folders),
                        max_per_mailbox,
                        acct.backfill_pause.clone(),
                    ),
                },
                |k| {
                    let (client, cache, account_id, mailboxes, max, pause) = k.payload.clone();
                    backfill::history_sync_stream(client, cache, account_id, mailboxes, max, pause)
                },
            ));
        }

        // Periodic full sync fallback (5 minutes)
        let has_any_client = self.accounts.iter().any(|a| a.client.is_some());
        if has_any_client {
            subs.push(Subscription::run(periodic_refresh_stream));
        }
        // Polling, for accounts whose server has no push (core policy, #17)
        if self
            .accounts
            .iter()
            .any(|a| a.client.is_some() && a.push != PushMode::Listening)
        {
            subs.push(Subscription::run(watch::poll_stream));
        }

        Subscription::batch(subs)
    }
}

#[cfg(test)]
#[path = "subscriptions_tests.rs"]
mod tests;
