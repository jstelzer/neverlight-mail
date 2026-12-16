//! Optimistic flag and move actions in flight, the rows they target, and the
//! errors they surface.

use neverlight_mail_core::config::AccountId;
use neverlight_mail_core::models::ThreadSummary;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    Move,
    Flag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryAction {
    Refresh,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoverableActionError {
    pub action: ActionKind,
    pub message: String,
    pub retry: RetryAction,
    pub email_id: Option<String>,
    pub mailbox_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorSurface {
    RecoverableAction(RecoverableActionError),
    Status { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagIntentKind {
    ToggleRead,
    ToggleStar,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MailboxIdentity {
    pub account_id: AccountId,
    pub mailbox_id: String,
}

/// A thread row: a thread as listed in one mailbox.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ThreadIdentity {
    pub account_id: AccountId,
    pub mailbox_id: String,
    pub thread_id: String,
}

impl ThreadIdentity {
    pub fn of(thread: &ThreadSummary) -> Self {
        Self {
            account_id: thread.account_id.clone(),
            mailbox_id: thread.mailbox_id.clone(),
            thread_id: thread.thread_id.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingFlagIntent {
    pub thread: ThreadIdentity,
    pub kind: FlagIntentKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingMoveIntent {
    pub thread: ThreadIdentity,
    pub source: MailboxIdentity,
    pub dest: MailboxIdentity,
}

/// Which list is on screen: a failed move puts its row back only there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShownList {
    Search,
    Folder(MailboxIdentity),
}

/// A row taken out of the list for a move: the row, its place, and the
/// list it left (`None`: one whose rows aren't threads).
#[derive(Debug, Clone)]
pub struct MovedRow {
    pub from: Option<ShownList>,
    pub index: usize,
    pub row: ThreadSummary,
}
