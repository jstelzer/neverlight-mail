//! Each account's push for Swift (#17): core's `push::watch` in a task,
//! and one wait over every account's (#253, #254).
//!
//! A session's push is a state, not a queue: how many changes it has had,
//! the types changed since Swift last said it handled them, and whether the
//! watch stopped. A wait reads it and takes nothing, so a wait whose Swift
//! caller was cancelled loses nothing: Swift says what it handled
//! (`FfiPushWaiter::seen`), and until it does, the next wait reports it
//! again.
//!
//! One wait covers every account (`FfiPushWaiter`) and returns as soon as
//! one has something. Swift can't cancel a call into Rust, so waiting per
//! account in a task group held one account's change until every other
//! account's wait ended (#253).

use super::error::guarded;
use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};
use std::time::Duration;

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::push::{self, ChangeCause, EventSourceConfig, PushStop, StateChange};
use tokio::sync::watch;
use tokio::task::AbortHandle;

use super::declarations::{FfiPushChange, FfiPushKind};
use super::ffi::FfiError;
use super::types::FfiJmapSession;

/// How long a wait waits before it returns `Nothing`: the idle loop's
/// heartbeat.
const WAIT: Duration = Duration::from_secs(300);

/// Bumped on every change to any account's push state: a waiter checks its
/// accounts again each time it moves.
static MOVED: LazyLock<watch::Sender<u64>> = LazyLock::new(|| watch::channel(0).0);

fn moved() {
    MOVED.send_modify(|n| *n = n.wrapping_add(1));
}

/// Why the watch stopped: core's `PushStop`, as Swift acts on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    /// Reconnect the account.
    Reconnect,
    /// No push here: poll, and watch again later.
    Poll,
}

#[derive(Default)]
struct Status {
    /// Changes and stops so far.
    count: u64,
    /// The count Swift has handled.
    seen: u64,
    /// The types changed since `seen`.
    types: BTreeSet<String>,
    /// Why the watch stopped, until Swift has handled it.
    stopped: Option<(Stop, String)>,
    /// The running watch.
    task: Option<AbortHandle>,
}

/// What a wait finds unhandled on one account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pending {
    pub count: u64,
    pub types: String,
    pub stopped: Option<(Stop, String)>,
}

/// One session's push.
pub(crate) struct Push {
    /// `None` in tests: nothing to watch.
    client: Option<JmapClient>,
    status: Mutex<Status>,
}

impl Push {
    pub(crate) fn new(client: JmapClient) -> Arc<Self> {
        Arc::new(Self {
            client: Some(client),
            status: Mutex::default(),
        })
    }

    fn status(&self) -> std::sync::MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Start the watch, unless it's running or its stop isn't handled yet
    /// (then the next wait after `seen` starts it: Swift's re-probe).
    pub(crate) fn watch(self: &Arc<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let mut status = self.status();
        if status.task.is_some() || status.stopped.is_some() {
            return;
        }
        let push = Arc::downgrade(self);
        let changes = push.clone();
        let task = tokio::spawn(async move {
            let stop = push::watch(&client, &EventSourceConfig::default(), move |change| {
                if let Some(push) = changes.upgrade() {
                    push.changed(changed_types(change));
                }
            })
            .await;
            if let Some(push) = push.upgrade() {
                push.stopped(&stop);
            }
        });
        status.task = Some(task.abort_handle());
    }

    pub(crate) fn changed(&self, types: impl IntoIterator<Item = String>) {
        let mut status = self.status();
        status.count += 1;
        status.types.extend(types);
        drop(status);
        moved();
    }

    pub(crate) fn stopped(&self, stop: &PushStop) {
        let why = match stop {
            PushStop::Reconnect(_) => Stop::Reconnect,
            PushStop::Poll(_) => Stop::Poll,
        };
        self.stopped_for(why, stop.error().to_string());
    }

    fn stopped_for(&self, why: Stop, message: String) {
        let mut status = self.status();
        status.count += 1;
        status.stopped = Some((why, message));
        status.task = None;
        drop(status);
        moved();
    }

    /// Swift handled everything up to `count`. Newer changes stay pending.
    pub(crate) fn seen(&self, count: u64) {
        let mut status = self.status();
        status.seen = status.seen.max(count);
        if status.seen >= status.count {
            status.types.clear();
            status.stopped = None;
        }
    }

    /// What Swift hasn't handled yet, if anything.
    pub(crate) fn pending(&self) -> Option<Pending> {
        let status = self.status();
        (status.count > status.seen).then(|| Pending {
            count: status.count,
            types: status.types.iter().cloned().collect::<Vec<_>>().join(","),
            stopped: status.stopped.clone(),
        })
    }
}

/// The types a change reports. An opened stream reports `*`, as the
/// subscription names every type: anything may have changed while it was
/// down (#257), or before a new watch opened (#297).
pub(crate) fn changed_types(change: StateChange) -> Vec<String> {
    match change.cause {
        ChangeCause::Pushed => change.changed.into_keys().collect(),
        ChangeCause::Opened => vec!["*".to_owned()],
    }
}

impl Drop for Push {
    fn drop(&mut self) {
        if let Some(task) = self.status().task.take() {
            task.abort();
        }
    }
}

/// A wait over every account's push. Swift makes one from its sessions,
/// waits once, and says what it handled to the same waiter, so it's marked
/// on the push the change came from even if a reconnect replaced the
/// session meanwhile.
pub struct FfiPushWaiter {
    /// Weak: a session dropped meanwhile (a reconnect) stops being waited
    /// on, and its watch stops with it.
    accounts: Mutex<Vec<(String, Weak<Push>)>>,
}

pub fn ffi_push_waiter() -> FfiPushWaiter {
    FfiPushWaiter {
        accounts: Mutex::default(),
    }
}

impl FfiPushWaiter {
    pub fn watch(&self, session: &FfiJmapSession) {
        self.add(session.account_id.clone(), &session.push);
    }

    pub(crate) fn add(&self, account_id: String, push: &Arc<Push>) {
        self.accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((account_id, Arc::downgrade(push)));
    }

    /// The first account with something unhandled, watching each that
    /// isn't; `Nothing` after `WAIT`.
    pub async fn wait(&self) -> Result<FfiPushChange, FfiError> {
        guarded(async move { Ok(self.wait_for(WAIT).await) }).await
    }

    /// That account's push is handled up to `count`.
    pub fn seen(&self, account_id: String, count: u64) {
        let push = self
            .accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(id, _)| *id == account_id)
            .and_then(|(_, push)| push.upgrade());
        if let Some(push) = push {
            push.seen(count);
        }
    }

    pub(crate) async fn wait_for(&self, timeout: Duration) -> FfiPushChange {
        let deadline = tokio::time::Instant::now() + timeout;
        let mut moves = MOVED.subscribe();
        loop {
            // Marked seen before looking, so a move during the look wakes
            // the wait below.
            moves.borrow_and_update();
            if let Some(change) = self.first_pending() {
                return change;
            }
            if tokio::time::timeout_at(deadline, moves.changed())
                .await
                .is_err()
            {
                return nothing();
            }
        }
    }

    fn first_pending(&self) -> Option<FfiPushChange> {
        let accounts = self
            .accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        accounts.into_iter().find_map(|(account_id, push)| {
            let push = push.upgrade()?;
            push.watch();
            push.pending().map(|pending| change(account_id, pending))
        })
    }
}

fn change(account_id: String, pending: Pending) -> FfiPushChange {
    let (kind, message) = match pending.stopped {
        None => (FfiPushKind::Changed, String::new()),
        Some((Stop::Reconnect, message)) => (FfiPushKind::Reconnect, message),
        Some((Stop::Poll, message)) => (FfiPushKind::Poll, message),
    };
    FfiPushChange {
        kind,
        account_id,
        types: pending.types,
        count: pending.count,
        message,
    }
}

fn nothing() -> FfiPushChange {
    FfiPushChange {
        kind: FfiPushKind::Nothing,
        account_id: String::new(),
        types: String::new(),
        count: 0,
        message: String::new(),
    }
}

#[cfg(test)]
impl Push {
    /// A push with nothing to watch, driven by the test.
    pub(crate) fn idle() -> Arc<Self> {
        Arc::new(Self {
            client: None,
            status: Mutex::default(),
        })
    }

    pub(crate) fn stop_for_test(&self, why: Stop) {
        self.stopped_for(why, "stopped".into());
    }
}

/// For the Swift boundary tests (#33): a change as a wait returns it.
pub fn ffi_fixture_push_change() -> FfiPushChange {
    change(
        "acct".into(),
        Pending {
            count: 3,
            types: "Email,Mailbox".into(),
            stopped: Some((Stop::Reconnect, "refused".into())),
        },
    )
}

#[cfg(test)]
#[path = "push_tests.rs"]
mod tests;
