mod actions;
mod apply;
mod compose;
mod images;
mod lanes;
mod navigation;
mod search;
mod sync;
mod watch;

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ratatui::prelude::Rect;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::config::AccountConfig;
use neverlight_mail_core::models::{
    AttachmentData, Folder, MessageSummary, PageEnd, ThreadCursor, ThreadEmail, ThreadSummary,
};
use neverlight_mail_core::session::JmapSession;
use neverlight_mail_core::store::CacheHandle;
use ratatui_image::picker::{Picker, ProtocolType};
use ratatui_image::thread::{ResizeRequest, ThreadProtocol};

use crate::compose::ComposeState;

// ---------------------------------------------------------------------------
// Error classification helpers
// ---------------------------------------------------------------------------

fn error_indicates_dead_session(e: &str) -> bool {
    let lower = e.to_lowercase();
    lower.contains("broken pipe")
        || lower.contains("connection reset")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("deadline has elapsed")
        || lower.contains("not connected")
        || lower.contains("connection refused")
        || lower.contains("eof")
}

// ---------------------------------------------------------------------------
// Background task results
// ---------------------------------------------------------------------------

pub enum BgResult {
    Folders {
        account_idx: usize,
        lane_epoch: u64,
        result: Result<Vec<Folder>, String>,
    },
    /// The first page of the selected mailbox's thread list.
    Threads {
        account_idx: usize,
        lane_epoch: u64,
        folder_idx: usize,
        mailbox_id: String,
        source: ThreadsSource,
        result: Result<(Vec<ThreadSummary>, PageEnd), String>,
    },
    /// The next page after `after` ("load more").
    MoreThreads {
        account_idx: usize,
        lane_epoch: u64,
        mailbox_id: String,
        after: ThreadCursor,
        result: Result<(Vec<ThreadSummary>, PageEnd), String>,
    },
    /// An opened conversation with its bodies.
    Conversation {
        account_id: String,
        lane_epoch: u64,
        thread_id: String,
        result: Result<Vec<ConversationEmail>, String>,
    },
    /// Flag change on a thread row completed (or failed: roll back)
    FlagOp {
        account_id: String,
        lane_epoch: u64,
        thread_id: String,
        /// The changed emails' previous flags, restored on failure
        rollback: Vec<ThreadEmail>,
        result: Result<(), String>,
    },
    /// Move operation completed (or failed — revert optimistic removal)
    MoveOp {
        account_id: String,
        lane_epoch: u64,
        destination_name: String,
        /// Original row + index for reinsertion on failure
        thread: Box<Option<(usize, ThreadSummary)>>,
        result: Result<(), String>,
    },
    SearchResults {
        lane_epoch: u64,
        result: Result<Vec<MessageSummary>, String>,
    },
    SendResult(Result<(), String>),
    /// Push state changed — trigger refresh
    PushStateChanged {
        account_idx: usize,
        watch_generation: u64,
    },
    /// Push stream ended or errored
    PushEnded {
        account_idx: usize,
        watch_generation: u64,
        error: Option<String>,
    },
    /// Re-spawn push watcher after a delay
    PushRetry {
        account_idx: usize,
    },
    /// Reconnect attempt completed
    Reconnected {
        account_idx: usize,
        result: Result<JmapClient, String>,
    },
    /// Backfill batch completed for a mailbox
    BackfillProgress {
        account_idx: usize,
        mailbox_id: String,
        position: u32,
        total: u32,
        completed: bool,
    },
    /// All mailboxes finished backfilling for an account
    BackfillComplete {
        account_idx: usize,
    },
}

/// Where a first page of threads came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadsSource {
    /// Read from the cache for instant display; a synced page follows.
    Cached,
    /// After delta sync and any server fetch: authoritative.
    Synced,
}

/// One email of an opened conversation, with its body text.
pub struct ConversationEmail {
    pub summary: MessageSummary,
    pub body: String,
    pub attachments: Vec<AttachmentData>,
}

/// How the thread list continues below its last row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListEnd {
    More(ThreadCursor),
    LoadingMore,
    End,
}

impl From<PageEnd> for ListEnd {
    fn from(end: PageEnd) -> Self {
        match end {
            PageEnd::More(cursor) => ListEnd::More(cursor),
            PageEnd::End => ListEnd::End,
        }
    }
}

// ---------------------------------------------------------------------------
// Per-account state
// ---------------------------------------------------------------------------

pub struct AccountState {
    pub config: AccountConfig,
    pub client: Option<JmapClient>,
    pub folders: Vec<Folder>,
    /// Consecutive reconnect failures (reset on success).
    pub reconnect_attempts: u32,
    /// Last error message for diagnostics.
    pub last_error: Option<String>,
    /// Monotonic generation counter for watcher identity.
    pub watch_generation: u64,
    /// Per-mailbox backfill progress: mailbox_id → (position, total).
    pub backfill_progress: HashMap<String, (u32, u32)>,
    /// Whether backfill is active for this account.
    pub backfill_active: bool,
    /// Pause flag — set during head sync to avoid contention.
    pub backfill_pause: Arc<AtomicBool>,
}

impl AccountState {
    /// Backoff duration for reconnect retries: 5s, 15s, 30s, 60s cap.
    pub fn reconnect_backoff(&self) -> Duration {
        let secs = match self.reconnect_attempts {
            0 => 5,
            1 => 15,
            2 => 30,
            _ => 60,
        };
        Duration::from_secs(secs)
    }
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

pub struct App {
    pub accounts: Vec<AccountState>,
    pub active_account: usize,
    pub cache: CacheHandle,
    /// The list: one row per thread (or per hit, for search results).
    pub threads: Vec<ThreadSummary>,
    pub list_end: ListEnd,
    /// Thread whose conversation the body pane shows.
    pub open_thread: Option<String>,
    /// That conversation's emails, oldest first, once loaded.
    pub conversation: Vec<ConversationEmail>,
    pub body_text: Option<String>,
    pub body_scroll: u16,
    pub selected_folder: usize,
    pub selected_thread: usize,
    pub focus: Focus,
    pub status: String,
    pub phase: Phase,
    pub search_active: bool,
    pub search_query: String,
    pub compose: Option<ComposeState>,
    pub bg_rx: mpsc::UnboundedReceiver<BgResult>,
    pub(super) bg_tx: mpsc::UnboundedSender<BgResult>,
    /// Layout rects set by ui::render each frame, used for mouse hit-testing.
    pub layout_rects: LayoutRects,
    /// Terminal image protocol picker (sixel/kitty/halfblocks).
    pub(super) picker: Option<Picker>,
    /// Picker-selected protocol for runtime diagnostics.
    pub picker_protocol: Option<ProtocolType>,
    /// Image protocols for inline image attachments in the current message body.
    pub image_protos: Vec<ThreadProtocol>,
    /// Index of the currently displayed image in the carousel.
    pub image_index: usize,
    /// Channel for image resize requests from ThreadProtocol.
    pub img_resize_rx: mpsc::UnboundedReceiver<ResizeRequest>,
    pub(super) img_resize_tx: mpsc::UnboundedSender<ResizeRequest>,
    /// Attachment summary for the open conversation (filename, mime_type, size).
    pub attachment_info: Vec<(String, String, usize)>,
    pub(super) lane_epochs: LaneEpochs,
    pub(super) lane_tasks: LaneTasks,
    pub(super) account_lane_epochs: AccountLaneEpochs,
    pub(super) account_lane_tasks: AccountLaneTasks,
    /// At most one delayed reconnect task per account.
    pub(super) reconnect_tasks: HashMap<usize, JoinHandle<()>>,
    /// At most one backfill task per account.
    pub(super) backfill_tasks: HashMap<usize, JoinHandle<()>>,
    pub diagnostics: Diagnostics,
}

/// Cached layout geometry for mouse hit-testing.
#[derive(Default, Clone)]
pub struct LayoutRects {
    pub folders: Rect,
    pub messages: Rect,
    pub body: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Folders,
    Messages,
    Body,
}

pub enum AppEvent {
    Continue,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Loading,
    Refreshing,
    Searching,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lane {
    Folder,
    Message,
    Search,
    Flag,
    Mutation,
}

#[derive(Default)]
pub(super) struct LaneEpochs {
    pub folder: u64,
    pub message: u64,
    pub search: u64,
    pub flag: u64,
    pub mutation: u64,
}

#[derive(Default)]
pub(super) struct LaneTasks {
    pub folder: Vec<JoinHandle<()>>,
    pub message: Option<JoinHandle<()>>,
    pub search: Option<JoinHandle<()>>,
    pub flag: Option<JoinHandle<()>>,
    pub mutation: Option<JoinHandle<()>>,
}

#[derive(Default)]
pub(super) struct AccountLaneEpochs {
    pub flag: HashMap<String, u64>,
    pub mutation: HashMap<String, u64>,
}

#[derive(Default)]
pub(super) struct AccountLaneTasks {
    pub flag: HashMap<String, JoinHandle<()>>,
    pub mutation: HashMap<String, JoinHandle<()>>,
}

#[derive(Default, Clone, Copy)]
pub struct LaneOpIds {
    pub folder: u64,
    pub message: u64,
    pub search: u64,
    pub flag: u64,
    pub mutation: u64,
}

#[derive(Default)]
pub struct Diagnostics {
    pub current_op_ids: LaneOpIds,
    pub toc_drift_count: u64,
    pub refresh_stuck_count: u64,
    pub refresh_timeout_count: u64,
    pub(super) next_op_id: u64,
    pub(super) refresh_started_at: Option<Instant>,
    pub(super) refresh_stuck_reported: bool,
    pub(super) refresh_timeout_reported: bool,
}

// ---------------------------------------------------------------------------
// Init
// ---------------------------------------------------------------------------

impl App {
    /// Convenience accessors for the active account.
    pub(super) fn active(&self) -> &AccountState {
        &self.accounts[self.active_account]
    }

    pub(super) fn active_client(&self) -> Option<JmapClient> {
        self.active().client.clone()
    }

    pub(super) fn active_account_id(&self) -> String {
        self.active().config.id.clone()
    }

    pub(super) fn account_idx_by_id(&self, account_id: &str) -> Option<usize> {
        self.accounts
            .iter()
            .position(|acct| acct.config.id == account_id)
    }

    pub(super) fn selected(&self) -> Option<&ThreadSummary> {
        self.threads.get(self.selected_thread)
    }

    /// The selected row and its account's index.
    pub(super) fn selected_with_account(&self) -> Option<(usize, ThreadSummary)> {
        let thread = self.selected()?.clone();
        let account_idx = self.account_idx_by_id(&thread.account_id)?;
        Some((account_idx, thread))
    }

    /// The mailbox of the selected folder in the active account.
    pub(super) fn selected_mailbox_id(&self) -> Option<String> {
        self.active()
            .folders
            .get(self.selected_folder)
            .map(|f| f.mailbox_id.clone())
    }

    /// What reply and forward act on: the newest email of the open
    /// conversation with its body, or else the selected row's newest email.
    pub(super) fn reply_target(&self) -> Option<(MessageSummary, Option<String>)> {
        let selected = self.selected()?;
        if self.open_thread.as_deref() == Some(selected.thread_id.as_str()) {
            if let Some(email) = self.conversation.last() {
                return Some((email.summary.clone(), Some(email.body.clone())));
            }
        }
        Some((selected.latest.clone(), None))
    }

    /// Clear the body pane.
    pub(super) fn close_conversation(&mut self) {
        self.open_thread = None;
        self.conversation.clear();
        self.body_text = None;
        self.body_scroll = 0;
        self.attachment_info.clear();
        self.image_protos.clear();
        self.image_index = 0;
    }

    pub fn active_folders(&self) -> &[Folder] {
        &self.active().folders
    }

    pub async fn with_accounts(accounts: Vec<AccountConfig>) -> anyhow::Result<Self> {
        let cache = CacheHandle::open("tui").map_err(|e| anyhow::anyhow!("{e}"))?;

        let mut account_states = Vec::new();
        for config in accounts {
            let client = JmapSession::connect(&config).await.ok().map(|(_, c)| c);
            let state = AccountState {
                config,
                client,
                folders: Vec::new(),
                reconnect_attempts: 0,
                last_error: None,
                watch_generation: 0,
                backfill_progress: HashMap::new(),
                backfill_active: false,
                backfill_pause: Arc::new(AtomicBool::new(false)),
            };
            account_states.push(state);
        }

        let (bg_tx, bg_rx) = mpsc::unbounded_channel();
        let (img_resize_tx, img_resize_rx) = mpsc::unbounded_channel();

        let mut app = App {
            accounts: account_states,
            active_account: 0,
            cache,
            threads: Vec::new(),
            list_end: ListEnd::End,
            open_thread: None,
            conversation: Vec::new(),
            body_text: None,
            body_scroll: 0,
            selected_folder: 0,
            selected_thread: 0,
            focus: Focus::Folders,
            status: "Starting…".into(),
            phase: Phase::Loading,
            search_active: false,
            search_query: String::new(),
            compose: None,
            bg_rx,
            bg_tx,
            layout_rects: LayoutRects::default(),
            picker: None,
            picker_protocol: None,
            image_protos: Vec::new(),
            image_index: 0,
            img_resize_rx,
            img_resize_tx,
            attachment_info: Vec::new(),
            lane_epochs: LaneEpochs::default(),
            lane_tasks: LaneTasks::default(),
            account_lane_epochs: AccountLaneEpochs::default(),
            account_lane_tasks: AccountLaneTasks::default(),
            reconnect_tasks: HashMap::new(),
            backfill_tasks: HashMap::new(),
            diagnostics: Diagnostics::default(),
        };

        app.spawn_load_folders();
        app.spawn_watchers();
        Ok(app)
    }
}
