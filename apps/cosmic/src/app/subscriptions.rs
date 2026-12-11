//! What the app listens to: keyboard shortcuts, each account's push stream,
//! history sync for accounts that opt in, and the periodic refresh.

use cosmic::iced::keyboard;
use cosmic::iced::{Event, Subscription};

use neverlight_mail_core::config::HistorySync;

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
            let _ = output.send(Message::Refresh).await;
        }
    })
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
                        match key {
                            keyboard::Key::Named(keyboard::key::Named::ArrowDown) => {
                                Some(Message::SelectionDown)
                            }
                            keyboard::Key::Named(keyboard::key::Named::ArrowUp) => {
                                Some(Message::SelectionUp)
                            }
                            keyboard::Key::Named(keyboard::key::Named::Enter) => {
                                Some(Message::ActivateSelection)
                            }
                            keyboard::Key::Character(ref c)
                                if c.as_str() == "/" && !modifiers.control() =>
                            {
                                Some(Message::SearchActivate)
                            }
                            keyboard::Key::Character(ref c)
                                if c.as_str() == "j" && !modifiers.control() =>
                            {
                                Some(Message::SelectionDown)
                            }
                            keyboard::Key::Character(ref c)
                                if c.as_str() == "k" && !modifiers.control() =>
                            {
                                Some(Message::SelectionUp)
                            }
                            keyboard::Key::Character(ref c)
                                if c.as_str() == "c" && !modifiers.control() =>
                            {
                                Some(Message::ComposeNew)
                            }
                            keyboard::Key::Character(ref c)
                                if c.eq_ignore_ascii_case("r") && !modifiers.control() =>
                            {
                                Some(Message::ComposeReply(compose::reply_scope(c)))
                            }
                            keyboard::Key::Character(ref c)
                                if c.as_str() == "f" && !modifiers.control() =>
                            {
                                Some(Message::ComposeForward)
                            }
                            keyboard::Key::Named(keyboard::key::Named::Escape) => {
                                Some(Message::SearchClear)
                            }
                            keyboard::Key::Named(keyboard::key::Named::F5) => {
                                Some(Message::Refresh)
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                }
            }));
        }

        // Per-account EventSource push streams
        for (i, acct) in self.accounts.iter().enumerate() {
            if let Some(client) = &acct.client {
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

        Subscription::batch(subs)
    }
}
