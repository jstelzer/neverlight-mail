//! The outbox (#11): Send queues the message (drafts.rs), and each account
//! drains its outbox once its folders sync, after a queue or retry, and when
//! the next attempt is due. While anything waits or failed, an Outbox row
//! sits under the account's folders; its list offers Retry, Edit (back to a
//! draft) and Discard.

use std::collections::HashMap;
use std::time::Duration;

use cosmic::app::Task;
use futures::future::{AbortHandle, Abortable};
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::drafts::outbox::{self, Drained};
use neverlight_mail_core::drafts::{self, Discarded, DraftId, OutboxItem, SavedDraft};
use neverlight_mail_core::store::{CacheHandle, Unqueued};
use neverlight_mail_core::submit;

use super::{AppModel, Message};

/// After a drain that failed outright (offline, say), the next try.
const DRAIN_AGAIN: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub enum OutboxMsg {
    /// Show this account's outbox in the list pane.
    Open(String),
    /// This account's next drain is due.
    Due(String),
    Drained(String, Result<DrainSummary, String>),
    /// An account's From addresses, the last sent from first (#152).
    Senders(String, Vec<String>),
    Listed(String, Result<Vec<OutboxItem>, String>),
    Retry(String, DraftId),
    Edit(String, DraftId),
    Discard(String, DraftId),
    Done(Result<Done, String>),
}

/// What a drain did, as a message carries it.
#[derive(Debug, Clone)]
pub struct DrainSummary {
    sent: usize,
    /// The first refusal, if any were refused.
    failed: Option<String>,
    next_attempt_at: Option<i64>,
}

impl From<Drained> for DrainSummary {
    fn from(drained: Drained) -> Self {
        DrainSummary {
            sent: drained.sent.len(),
            failed: drained.failed.into_iter().next().map(|(_, error)| error),
            next_attempt_at: drained.next_attempt_at,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Done {
    Retried(String),
    Edit(Box<SavedDraft>),
    Discarded(Option<String>),
    /// Being sent right now: it can't be changed.
    Sending,
}

#[derive(Default)]
pub struct Outbox {
    /// Each account's outbox, by account ID.
    lists: HashMap<String, Vec<OutboxItem>>,
    /// The account whose outbox the list pane shows.
    open: Option<String>,
    /// At most one pending drain per account.
    timers: HashMap<String, AbortHandle>,
}

impl Outbox {
    /// What waits or failed in an account's outbox.
    pub fn items(&self, account_id: &str) -> &[OutboxItem] {
        self.lists.get(account_id).map_or(&[], Vec::as_slice)
    }

    /// The account whose outbox is open, if any.
    pub fn open(&self) -> Option<&str> {
        self.open.as_deref()
    }

    /// A folder was selected: the list pane shows it again.
    pub(super) fn close(&mut self) {
        self.open = None;
    }
}

impl AppModel {
    pub(super) fn handle_outbox(&mut self, message: OutboxMsg) -> Task<Message> {
        match message {
            OutboxMsg::Open(account_id) => {
                self.threads.clear();
                self.selected_thread = None;
                self.clear_conversation();
                self.status_message = "Outbox".into();
                self.outbox.open = Some(account_id.clone());
                return self.list_outbox(&account_id);
            }
            OutboxMsg::Due(account_id) => return self.drain_outbox(&account_id),
            OutboxMsg::Drained(account_id, result) => return self.drained(account_id, result),
            OutboxMsg::Senders(account_id, senders) => {
                let Some(i) = self.account_index(&account_id) else {
                    return Task::none();
                };
                self.accounts[i].senders = senders;
                // A message open in compose keeps the From it has: the list
                // reorders, so find it again.
                let chosen = self.compose_cached_from.get(self.compose_from).cloned();
                self.refresh_compose_cache();
                if let Some(chosen) = chosen {
                    self.compose_from = self
                        .compose_cached_from
                        .iter()
                        .position(|a| *a == chosen)
                        .unwrap_or(0);
                }
            }
            OutboxMsg::Listed(account_id, Ok(items)) => {
                if items.is_empty() && self.outbox.open.as_ref() == Some(&account_id) {
                    self.outbox.open = None;
                    self.status_message = "The outbox is empty".into();
                }
                self.outbox.lists.insert(account_id, items);
            }
            OutboxMsg::Listed(_, Err(e)) => self.status_message = e,
            OutboxMsg::Retry(account_id, id) => {
                return self.outbox_action(Action::Retry, account_id, id);
            }
            OutboxMsg::Edit(account_id, id) => {
                return self.outbox_action(Action::Edit, account_id, id);
            }
            OutboxMsg::Discard(account_id, id) => {
                return self.outbox_action(Action::Discard, account_id, id);
            }
            OutboxMsg::Done(result) => return self.outbox_done(result),
        }
        Task::none()
    }

    /// Send what's due in an account's outbox, if it's connected; else its
    /// next folder sync drains it.
    pub(super) fn drain_outbox(&mut self, account_id: &str) -> Task<Message> {
        if let Some(timer) = self.outbox.timers.remove(account_id) {
            timer.abort();
        }
        let client = self
            .account_index(account_id)
            .and_then(|i| self.accounts[i].client.clone());
        let (Some(cache), Some(client)) = (self.cache.clone(), client) else {
            return Task::none();
        };
        let account_id = account_id.to_owned();
        cosmic::task::future(async move {
            let result = outbox::drain(&client, &cache, &account_id)
                .await
                .map(DrainSummary::from)
                .map_err(|e| e.to_string());
            Message::Outbox(OutboxMsg::Drained(account_id, result))
        })
    }

    /// An account's From addresses, the last sent from first (core
    /// `ordered_senders`, #152). A cache that can't be read only loses the
    /// ordering.
    fn load_senders(&self, account_id: &str) -> Task<Message> {
        let Some(acct) = self.account_index(account_id).map(|i| &self.accounts[i]) else {
            return Task::none();
        };
        let (Some(cache), Some(client)) = (self.cache.clone(), acct.client.clone()) else {
            return Task::none();
        };
        let configured = acct.config.email_addresses.clone();
        let account_id = account_id.to_owned();
        cosmic::task::future(async move {
            let sent_from = cache
                .sent_from(account_id.clone())
                .await
                .unwrap_or_default();
            let senders =
                submit::ordered_senders(&sent_from, &configured, &[], &client.signed_in_as());
            Message::Outbox(OutboxMsg::Senders(account_id, senders))
        })
    }

    /// Reload an account's outbox for the sidebar and the list.
    pub(super) fn list_outbox(&self, account_id: &str) -> Task<Message> {
        let Some(cache) = self.cache.clone() else {
            return Task::none();
        };
        let account_id = account_id.to_owned();
        cosmic::task::future(async move {
            let result = outbox::list(&cache, &account_id)
                .await
                .map_err(|e| format!("Couldn't read the outbox: {e}"));
            Message::Outbox(OutboxMsg::Listed(account_id, result))
        })
    }

    fn drained(
        &mut self,
        account_id: String,
        result: Result<DrainSummary, String>,
    ) -> Task<Message> {
        let wait = match result {
            Ok(drained) => {
                if let Some(error) = &drained.failed {
                    self.status_message = format!("Not sent: {error}");
                } else if drained.sent > 0 {
                    self.status_message = match drained.sent {
                        1 => "Message sent".into(),
                        n => format!("{n} messages sent"),
                    };
                }
                drained.next_attempt_at.map(|at| {
                    let ms = at.saturating_sub(now_ms()).max(0);
                    Duration::from_millis(ms.unsigned_abs())
                })
            }
            Err(e) => {
                // Only a due message makes a drain touch the server.
                log::warn!("{account_id}: outbox drain failed: {e}");
                self.status_message = format!("Not sent yet, in the Outbox: {e}");
                Some(DRAIN_AGAIN)
            }
        };
        // A drain runs on connecting and after each send: reload the From
        // list then.
        let list = Task::batch([
            self.list_outbox(&account_id),
            self.load_senders(&account_id),
        ]);
        let Some(wait) = wait else {
            return list;
        };
        let (handle, registration) = AbortHandle::new_pair();
        if let Some(old) = self.outbox.timers.insert(account_id.clone(), handle) {
            old.abort();
        }
        let timer = cosmic::task::future(async move {
            let sleep = Abortable::new(tokio::time::sleep(wait), registration);
            match sleep.await {
                Ok(()) => Message::Outbox(OutboxMsg::Due(account_id)),
                Err(_) => Message::Noop,
            }
        });
        Task::batch([list, timer])
    }

    fn outbox_action(&mut self, action: Action, account_id: String, id: DraftId) -> Task<Message> {
        let Some(cache) = self.cache.clone() else {
            return Task::none();
        };
        let client = self
            .account_index(&account_id)
            .and_then(|i| self.accounts[i].client.clone());
        cosmic::task::future(async move {
            let result = match action {
                Action::Retry => outbox::retry(&cache, &id)
                    .await
                    .map(|()| Done::Retried(account_id))
                    .map_err(|e| format!("Couldn't retry: {e}")),
                Action::Edit => edit(&cache, id).await,
                Action::Discard => discard(client, &cache, id).await,
            };
            Message::Outbox(OutboxMsg::Done(result))
        })
    }

    fn outbox_done(&mut self, result: Result<Done, String>) -> Task<Message> {
        let mut tasks = Vec::new();
        match result {
            Ok(Done::Retried(account_id)) => {
                self.status_message = "Sending again…".into();
                tasks.push(self.drain_outbox(&account_id));
            }
            Ok(Done::Edit(saved)) => {
                if self.compose_phase.is_open() {
                    self.status_message = "Close compose first".into();
                } else {
                    self.open_resumed(*saved);
                }
            }
            Ok(Done::Discarded(None)) => self.status_message = "Discarded".into(),
            Ok(Done::Discarded(Some(why))) => {
                self.status_message =
                    format!("Discarded here; still in Drafts on the server: {why}");
            }
            Ok(Done::Sending) => self.status_message = "It's being sent right now".into(),
            Err(e) => self.status_message = e,
        }
        let accounts: Vec<String> = self.outbox.lists.keys().cloned().collect();
        tasks.extend(accounts.iter().map(|id| self.list_outbox(id)));
        Task::batch(tasks)
    }
}

#[derive(Clone, Copy)]
enum Action {
    Retry,
    Edit,
    Discard,
}

/// Take a message out of the outbox and open it as a draft.
async fn edit(cache: &CacheHandle, id: DraftId) -> Result<Done, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Couldn't edit it: {e}");
    match outbox::unqueue(cache, &id).await.map_err(|e| fail(&e))? {
        Unqueued::Sending => return Ok(Done::Sending),
        Unqueued::Done | Unqueued::NotQueued => {}
    }
    let saved = cache.load_draft(id).await.map_err(|e| fail(&e))?;
    let saved = saved.ok_or_else(|| fail(&"it's gone (sent or discarded)"))?;
    Ok(Done::Edit(Box::new(saved)))
}

/// Take a message out of the outbox and delete it, here and on the server.
async fn discard(
    client: Option<JmapClient>,
    cache: &CacheHandle,
    id: DraftId,
) -> Result<Done, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Couldn't discard it: {e}");
    match outbox::unqueue(cache, &id).await.map_err(|e| fail(&e))? {
        Unqueued::Sending => return Ok(Done::Sending),
        Unqueued::Done | Unqueued::NotQueued => {}
    }
    let Some(client) = client else {
        return match cache.discard_draft(id).await.map_err(|e| fail(&e))? {
            None => Ok(Done::Discarded(None)),
            Some(_) => Ok(Done::Discarded(Some("not connected".into()))),
        };
    };
    match drafts::discard(&client, cache, &id)
        .await
        .map_err(|e| fail(&e))?
    {
        Discarded::Everywhere => Ok(Done::Discarded(None)),
        Discarded::ServerCopyLeft { failure, .. } => Ok(Done::Discarded(Some(failure.message))),
    }
}

/// Milliseconds since the Unix epoch, as the outbox counts them.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}
