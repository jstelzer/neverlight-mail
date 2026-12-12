use cosmic::app::Task;
use futures::SinkExt;
use neverlight_mail_core::client::JmapClient;
use std::time::Instant;

use neverlight_mail_core::error::{Failure, Recovery};
use neverlight_mail_core::policy::{Doing, POLL_INTERVAL, PUSH_REPROBE_AFTER, Urgency};
use neverlight_mail_core::push::{self, EventSourceConfig, PushStop};

use super::{AppModel, Message, PushMode};

/// Watches an account's EventSource push stream (core `push::watch`, which
/// listens again by itself) and maps state changes into app messages. Ends
/// only to reconnect or to poll.
pub(super) fn push_watch_stream(
    client: JmapClient,
    account_id: String,
) -> impl futures::Stream<Item = Message> {
    cosmic::iced::stream::channel(50, async move |mut output| {
        let aid = account_id.clone();
        let mut sender = output.clone();
        let stop = push::watch(
            &client,
            &EventSourceConfig::default(),
            move |_state_change| {
                // Fire-and-forget send; the channel buffers up to 50
                let _ = sender.try_send(Message::PushStateChanged(aid.clone()));
            },
        )
        .await;
        let error = stop.error().to_string();
        let message = match stop {
            PushStop::Reconnect(_) => Message::PushReconnect(account_id, error),
            PushStop::Poll(_) => Message::PushPoll(account_id, error),
        };
        let _ = output.send(message).await;
    })
}

/// Emits `PollTick` every `POLL_INTERVAL` while an account polls.
pub(super) fn poll_stream() -> impl futures::Stream<Item = Message> {
    cosmic::iced::stream::channel(1, async move |mut output| {
        let mut interval = tokio::time::interval(POLL_INTERVAL);
        interval.tick().await; // skip immediate first tick
        loop {
            interval.tick().await;
            let _ = output.send(Message::PollTick).await;
        }
    })
}

impl AppModel {
    pub(super) fn handle_watch(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::PushStateChanged(ref account_id) => {
                log::debug!("Push state change for account {}", account_id);
                return self.dispatch(Message::Refresh(Urgency::Forced));
            }

            Message::PushReconnect(ref account_id, ref error) => {
                log::warn!("Push refused for account {account_id}: {error}");
                if let Some(idx) = self.account_index(account_id) {
                    let failure = Failure {
                        recovery: Recovery::Reconnect,
                        message: error.clone(),
                    };
                    return self.handle_failure(idx, &failure, Doing::Sync);
                }
            }

            Message::PushPoll(ref account_id, ref error) => {
                log::info!("No push for account {account_id} ({error}); polling");
                if let Some(idx) = self.account_index(account_id) {
                    self.accounts[idx].last_error = Some(error.clone());
                    self.accounts[idx].push = PushMode::Polling {
                        since: Instant::now(),
                    };
                }
            }

            Message::PollTick => {
                // Polling long enough: dropping Polling brings the push
                // subscription back, which tries push again.
                for acct in &mut self.accounts {
                    if let PushMode::Polling { since } = acct.push
                        && since.elapsed() >= PUSH_REPROBE_AFTER
                    {
                        acct.push = PushMode::Listening;
                    }
                }
                return self.dispatch(Message::Refresh(Urgency::Routine));
            }

            Message::SyncRetry(ref account_id, ticket) => {
                let due = self
                    .account_index(account_id)
                    .is_some_and(|idx| self.accounts[idx].sync_retry.due(ticket));
                if due {
                    return self.dispatch(Message::Refresh(Urgency::Routine));
                }
            }

            _ => {}
        }
        Task::none()
    }
}
