//! The outbox (#11): Ctrl-S queues a message (drafts.rs), and each account
//! drains its outbox when it connects, after a queue or retry, and when the
//! next attempt is due. While anything waits or failed, an Outbox row sits
//! under the folders; its list takes `r` retry, `e`/Enter edit (back to a
//! draft) and `d` discard.

use std::collections::HashMap;
use std::time::Duration;

use crossterm::event::KeyCode;
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::drafts::outbox::{self, Drained};
use neverlight_mail_core::drafts::{self, Discarded, DraftId, OutboxItem, SavedDraft};
use neverlight_mail_core::store::{CacheHandle, Unqueued};
use neverlight_mail_core::submit;
use tokio::task::JoinHandle;

use super::{App, AppEvent, BgResult, Focus};

/// The outbox list's keys, for the status line.
pub(super) const OUTBOX_KEYS: &str = "r retry, e edit, d discard";

/// After a drain that failed outright (offline, say), the next try.
const DRAIN_AGAIN: Duration = Duration::from_secs(60);

pub enum OutboxResult {
    /// Account `.0`'s next drain is due.
    Due(usize),
    Drained(usize, Result<Drained, String>),
    /// Account `.0`'s From addresses, the last sent from first (#152).
    Senders(usize, Vec<String>),
    /// An account's outbox, for the list.
    Listed(String, Result<Vec<OutboxItem>, String>),
    /// An outbox action finished: what to say, and a draft to open.
    Done(Result<Done, String>),
}

pub enum Done {
    Retried(usize),
    Edit(Box<SavedDraft>),
    Discarded(Option<String>),
    /// Being sent right now: it can't be changed.
    Sending,
}

#[derive(Default)]
pub struct Outbox {
    /// The active account's outbox.
    pub items: Vec<OutboxItem>,
    pub selected: usize,
    /// At most one pending drain per account.
    timers: HashMap<usize, JoinHandle<()>>,
}

impl App {
    /// Whether the Outbox row is shown under the folders.
    pub fn outbox_shown(&self) -> bool {
        !self.outbox.items.is_empty()
    }

    /// Whether the Outbox row is the selected one.
    pub fn in_outbox(&self) -> bool {
        self.outbox_shown() && self.selected_folder == self.active().folders.len()
    }

    /// Rows in the folder pane: the folders, then the Outbox if shown.
    pub(super) fn folder_rows(&self) -> usize {
        self.active().folders.len() + usize::from(self.outbox_shown())
    }

    pub(super) fn apply_outbox(&mut self, result: OutboxResult) {
        match result {
            OutboxResult::Due(account) => self.spawn_drain(account),
            OutboxResult::Drained(account, result) => self.drained(account, result),
            OutboxResult::Senders(account, senders) => {
                if let Some(acct) = self.accounts.get_mut(account) {
                    acct.senders = senders;
                }
            }
            OutboxResult::Listed(account_id, result) => self.listed(&account_id, result),
            OutboxResult::Done(Ok(done)) => {
                self.status = match done {
                    Done::Retried(account) => {
                        self.spawn_drain(account);
                        "Sending again…".into()
                    }
                    Done::Edit(saved) => {
                        self.open_resumed(*saved);
                        self.status.clone()
                    }
                    Done::Discarded(None) => "Discarded.".into(),
                    Done::Discarded(Some(why)) => {
                        format!("Discarded here; still in Drafts on the server: {why}")
                    }
                    Done::Sending => "It's being sent right now.".into(),
                };
                self.refresh_outbox();
            }
            OutboxResult::Done(Err(e)) => {
                self.status = e;
                self.refresh_outbox();
            }
        }
    }

    /// Send what's due in `account`'s outbox, if it's connected; else its
    /// connecting drains it.
    pub(super) fn spawn_drain(&mut self, account: usize) {
        if let Some(timer) = self.outbox.timers.remove(&account) {
            timer.abort();
        }
        let Some(acct) = self.accounts.get(account) else {
            return;
        };
        let Some(client) = acct.client.clone() else {
            return;
        };
        let account_id = acct.config.id.clone();
        let configured = acct.config.email_addresses.clone();
        let (cache, tx) = (self.cache.clone(), self.bg_tx.clone());
        tokio::spawn(async move {
            let result = outbox::drain(&client, &cache, &account_id)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(BgResult::Outbox(OutboxResult::Drained(account, result)));
            // A drain runs on connecting and after each send: the From list
            // then is up to date. A cache that can't be read only loses the
            // ordering.
            let sent_from = cache.sent_from(account_id).await.unwrap_or_default();
            let senders =
                submit::ordered_senders(&sent_from, &configured, &[], &client.signed_in_as());
            let _ = tx.send(BgResult::Outbox(OutboxResult::Senders(account, senders)));
        });
    }

    /// Reload the active account's outbox for the list.
    pub(super) fn refresh_outbox(&self) {
        let account_id = self.active_account_id();
        let (cache, tx) = (self.cache.clone(), self.bg_tx.clone());
        tokio::spawn(async move {
            let result = outbox::list(&cache, &account_id)
                .await
                .map_err(|e| format!("Couldn't read the outbox: {e}"));
            let _ = tx.send(BgResult::Outbox(OutboxResult::Listed(account_id, result)));
        });
    }

    /// Keys in the outbox list. `None`: not the outbox's, handle as usual.
    pub(super) fn handle_outbox_key(&mut self, key: KeyCode) -> Option<AppEvent> {
        if !(self.in_outbox() && self.focus == Focus::Messages) {
            return None;
        }
        match key {
            KeyCode::Up | KeyCode::Char('k') => {
                self.outbox.selected = self.outbox.selected.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.outbox.selected + 1 < self.outbox.items.len() {
                    self.outbox.selected += 1;
                }
            }
            KeyCode::Char('r') => self.outbox_action(Action::Retry),
            KeyCode::Char('e') | KeyCode::Enter => self.outbox_action(Action::Edit),
            KeyCode::Char('d') => self.outbox_action(Action::Discard),
            _ => return None,
        }
        Some(AppEvent::Continue)
    }

    /// The Outbox row was selected: list it in place of the threads.
    pub(super) fn open_outbox(&mut self) {
        self.threads.clear();
        self.selected_thread = 0;
        self.close_conversation();
        // As a folder's loaded list takes the focus.
        self.focus = Focus::Messages;
        self.status = format!("Outbox — {OUTBOX_KEYS}");
        self.refresh_outbox();
    }

    fn drained(&mut self, account: usize, result: Result<Drained, String>) {
        let label = &self.accounts[account].config.label;
        let next = match result {
            Ok(drained) => {
                let sent = drained.sent.len();
                if let Some((_, error)) = drained.failed.first() {
                    self.status = format!("{label}: not sent: {error}");
                } else if sent > 0 {
                    self.status = match sent {
                        1 => "Message sent.".into(),
                        n => format!("{n} messages sent."),
                    };
                }
                drained.next_attempt_at.map(|at| {
                    let ms = at.saturating_sub(outbox_now_ms()).max(0);
                    Duration::from_millis(ms.unsigned_abs())
                })
            }
            Err(e) => {
                // Only a due message makes a drain touch the server.
                log::warn!("{label}: outbox drain failed: {e}");
                self.status = format!("{label}: not sent yet, in the Outbox: {e}");
                Some(DRAIN_AGAIN)
            }
        };
        if let Some(wait) = next {
            let tx = self.bg_tx.clone();
            let timer = tokio::spawn(async move {
                tokio::time::sleep(wait).await;
                let _ = tx.send(BgResult::Outbox(OutboxResult::Due(account)));
            });
            if let Some(old) = self.outbox.timers.insert(account, timer) {
                old.abort();
            }
        }
        if account == self.active_account {
            self.refresh_outbox();
        }
    }

    fn listed(&mut self, account_id: &str, result: Result<Vec<OutboxItem>, String>) {
        if account_id != self.active_account_id() {
            return;
        }
        let items = match result {
            Ok(items) => items,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        let was_open = self.in_outbox();
        self.outbox.items = items;
        self.outbox.selected = self
            .outbox
            .selected
            .min(self.outbox.items.len().saturating_sub(1));
        if was_open && !self.outbox_shown() {
            // Emptied while open: back to the last folder.
            self.selected_folder = self.active().folders.len().saturating_sub(1);
            self.spawn_load_threads();
        }
    }

    fn outbox_action(&mut self, action: Action) {
        let Some(item) = self.outbox.items.get(self.outbox.selected) else {
            return;
        };
        let id = item.id.clone();
        let Some(account) = self.account_idx_by_id(&item.account_id) else {
            return;
        };
        let client = self.accounts[account].client.clone();
        let (cache, tx) = (self.cache.clone(), self.bg_tx.clone());
        tokio::spawn(async move {
            let result = match action {
                Action::Retry => outbox::retry(&cache, &id)
                    .await
                    .map(|()| Done::Retried(account))
                    .map_err(|e| format!("Couldn't retry: {e}")),
                Action::Edit => edit(&cache, id).await,
                Action::Discard => discard(client, &cache, id).await,
            };
            let _ = tx.send(BgResult::Outbox(OutboxResult::Done(result)));
        });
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
fn outbox_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}
