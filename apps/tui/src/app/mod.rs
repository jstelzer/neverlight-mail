mod actions;
mod apply;
mod attachments;
mod bg_result;
pub use attachments::PICKER_KEYS;
pub use bg_result::BgResult;
mod compose;
mod contacts;
pub use contacts::{BOOK_KEYS, Book, ContactsPanel};
mod drafts;
pub(crate) mod folders;
pub use folders::{FolderChange, FolderPanel, FolderStep};
mod images;
mod lanes;
mod mailto;
mod mark_read;
mod masked_email;
pub use masked_email::{
    FormFor, MASKED_KEYS, MaskedList, MaskedPanel, NewField, NewForm, SIGN_IN_KEYS, Sending,
    rows as masked_rows, state_label,
};
mod move_picker;
pub use move_picker::{MOVE_KEYS, MovePicker};
mod navigation;
mod notify;
pub use notify::Passage;
mod original;
mod outbox;
pub(crate) mod rules;
pub use original::{Origin as OriginalOrigin, Showing as OriginalShowing};
pub use outbox::Outbox;
mod search;
pub use search::{SearchMode, SearchState, order_label};
mod sync;
mod trusted;
pub use trusted::{TRUST_KEYS, TrustPanel, level_label};
#[cfg(test)]
pub(crate) mod test_support;
mod vacation;
pub use vacation::{Field, PANEL_KEYS, PanelStep, VacationPanel};
mod watch;

use neverlight_mail_core::policy::{RefreshGate, SyncRetry};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ratatui::prelude::Rect;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::config::AccountConfig;
use neverlight_mail_core::models::{
    AttachmentData, Folder, MessageSummary, PageEnd, ThreadCursor, ThreadSummary,
};
use neverlight_mail_core::session::JmapSession;
use neverlight_mail_core::store::CacheHandle;
use ratatui_image::picker::{Picker, ProtocolType};
use ratatui_image::thread::{ResizeRequest, ThreadProtocol};

use crate::compose::ComposeState;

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
    /// Retries of syncs that failed with `RetryLater` (core policy, #146).
    pub sync_retry: SyncRetry,
    /// From addresses, the last sent from first (core `ordered_senders`,
    /// #152); empty until the first drain. A new message starts on the first.
    pub senders: Vec<String>,
    /// Monotonic generation counter for watcher identity.
    pub watch_generation: u64,
    /// Polls while the server has no push; aborted when a watcher starts.
    pub poll_task: Option<JoinHandle<()>>,
    /// History sync pause flag: set during head sync to avoid contention.
    pub backfill_pause: Arc<AtomicBool>,
    /// Its auto-reply, read when its folders load (#178).
    pub auto_reply: vacation::AutoReplyState,
    /// Its masked addresses (#177), from the cache, then the server.
    pub masked: masked_email::MaskedEmails,
    /// Its masked list's reads and changes (#256): a read sent before a
    /// change doesn't replace the list.
    pub masked_reads: neverlight_mail_core::policy::ReadGuard,
    /// Whether its address books are syncing (#179): one sync at a time.
    pub contacts: contacts::ContactsSyncing,
    /// What its new-mail notices go by (#328).
    pub news: notify::AccountNews,
}

impl AccountState {
    fn new(config: AccountConfig, client: Option<JmapClient>) -> AccountState {
        AccountState {
            config,
            client,
            folders: Vec::new(),
            reconnect_attempts: 0,
            sync_retry: SyncRetry::new(),
            senders: Vec::new(),
            last_error: None,
            watch_generation: 0,
            poll_task: None,
            backfill_pause: Arc::new(AtomicBool::new(false)),
            auto_reply: vacation::AutoReplyState::default(),
            masked: masked_email::MaskedEmails::default(),
            masked_reads: Default::default(),
            contacts: contacts::ContactsSyncing::Idle,
            news: notify::AccountNews::default(),
        }
    }
}

impl AccountState {}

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
    /// The search being typed or looked at (#222).
    pub search: Option<search::SearchState>,
    pub compose: Option<ComposeState>,
    /// A `mailto:` link waiting for compose to close (#330).
    pub pending_mailto: Option<neverlight_mail_core::mailto::MailtoRequest>,
    /// The active account's outbox and each account's next drain (#11).
    pub outbox: Outbox,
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
    /// The attachment list (`v`), open at this row.
    pub attachment_list: Option<usize>,
    /// The auto-reply panel (`A`), while open.
    pub vacation: Option<vacation::VacationPanel>,
    /// The masked-address list (`M`), while open.
    pub masked_panel: Option<masked_email::MaskedPanel>,
    /// The address book (`C`, #179), while open.
    pub contacts_panel: Option<contacts::ContactsPanel>,
    /// The folder panel (`F`, #331), while open.
    pub folder_panel: Option<folders::FolderPanel>,
    /// The move picker (`m`, #334), while open.
    pub move_picker: Option<MovePicker>,
    /// The original HTML shown (#36), in a window or inline.
    pub original: Option<original::OriginalView>,
    pub(super) original_sessions: u64,
    /// Trusted senders (#215): `t`'s list, and what was shown by itself.
    pub trusted: trusted::Trusted,
    /// Sorting rules (#339): each account's last look, and `S`'s panel.
    pub rules: rules::SortingRules,
    /// Saved view choices: where `O` shows the original.
    pub(super) view: neverlight_mail_core::config::ViewConfig,
    /// The TUI's own choices (#325: when an opened conversation is marked read).
    pub(super) prefs: neverlight_mail_core::config::ClientPrefs,
    /// Bumped by each conversation opened and each `R`: a mark-read wait
    /// started under an older one does nothing.
    pub(super) mark_read_epoch: u64,
    /// Notices not yet written to the terminal (#328).
    pub(super) notices: Vec<u8>,
    pub(super) passage: Passage,
    pub(super) lane_epochs: LaneEpochs,
    pub(super) lane_tasks: LaneTasks,
    pub(super) account_lane_tasks: AccountLaneTasks,
    /// At most one delayed reconnect task per account.
    pub(super) reconnect_tasks: HashMap<usize, JoinHandle<()>>,
    /// The refresh lane: whether a refresh starts, queues or is stuck (core
    /// policy, #17).
    pub(super) refresh_gate: RefreshGate,
    /// At most one history sync task per account.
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
    /// Sign this account in again with the browser (#177): `main` leaves
    /// the screen for it, then hands the result to `App::signed_in_again`.
    SignInAgain(usize),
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

/// The per-account lanes: each runs its account's changes one at a time.
#[derive(Debug, Clone, Copy)]
pub(super) enum AccountLane {
    Flag,
    Mutation,
}

/// Each account's last task on a lane, which the next one waits for.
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
    pub(super) next_op_id: u64,
}

// ---------------------------------------------------------------------------
// Init
// ---------------------------------------------------------------------------

impl App {
    /// Convenience accessors for the active account.
    pub(crate) fn active(&self) -> &AccountState {
        &self.accounts[self.active_account]
    }

    pub(super) fn active_client(&self) -> Option<JmapClient> {
        self.active().client.clone()
    }

    pub(crate) fn active_account_id(&self) -> String {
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
        if let Some(email) = self.open_email() {
            return Some((email.summary.clone(), Some(email.body.clone())));
        }
        Some((self.selected()?.latest.clone(), None))
    }

    /// The newest email of the selected row's thread, if it's open.
    pub(super) fn open_email(&self) -> Option<&ConversationEmail> {
        let selected = self.selected()?;
        let open = self.open_thread.as_deref() == Some(selected.thread_id.as_str());
        self.conversation.last().filter(|_| open)
    }

    /// Clear the body pane.
    pub(super) fn close_conversation(&mut self) {
        self.close_trusted_original();
        self.open_thread = None;
        self.conversation.clear();
        self.body_text = None;
        self.body_scroll = 0;
        self.attachment_info.clear();
        self.attachment_list = None;
        self.image_protos.clear();
        self.image_index = 0;
    }

    pub fn active_folders(&self) -> &[Folder] {
        &self.active().folders
    }

    pub async fn with_accounts(accounts: Vec<AccountConfig>) -> anyhow::Result<Self> {
        let cache = CacheHandle::open("tui").map_err(|e| anyhow::anyhow!("{e}"))?;
        neverlight_mail_core::config::finish_removals(&cache).await;

        let mut account_states = Vec::new();
        for config in accounts {
            let client = JmapSession::connect(&config).await.ok().map(|(_, c)| c);
            account_states.push(AccountState::new(config, client));
        }

        let mut app = App::new(
            cache,
            account_states,
            neverlight_mail_core::config::ViewConfig::load(),
            neverlight_mail_core::config::ClientPrefs::load(
                neverlight_mail_core::config::Client::Tui,
            ),
        );
        app.spawn_load_folders();
        app.look_for_rules_everywhere();
        app.spawn_watchers();
        app.refresh_outbox();
        Ok(app)
    }

    /// The app over `cache` and `accounts`, nothing started yet.
    fn new(
        cache: CacheHandle,
        accounts: Vec<AccountState>,
        view: neverlight_mail_core::config::ViewConfig,
        prefs: neverlight_mail_core::config::ClientPrefs,
    ) -> App {
        let (bg_tx, bg_rx) = mpsc::unbounded_channel();
        let (img_resize_tx, img_resize_rx) = mpsc::unbounded_channel();

        App {
            accounts,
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
            search: None,
            compose: None,
            pending_mailto: None,
            outbox: Outbox::default(),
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
            attachment_list: None,
            vacation: None,
            masked_panel: None,
            contacts_panel: None,
            folder_panel: None,
            move_picker: None,
            original: None,
            original_sessions: 0,
            trusted: trusted::Trusted::default(),
            rules: rules::SortingRules::default(),
            view,
            prefs,
            mark_read_epoch: 0,
            notices: Vec::new(),
            passage: Passage::default(),
            lane_epochs: LaneEpochs::default(),
            lane_tasks: LaneTasks::default(),
            account_lane_tasks: AccountLaneTasks::default(),
            reconnect_tasks: HashMap::new(),
            refresh_gate: RefreshGate::new(),
            backfill_tasks: HashMap::new(),
            diagnostics: Diagnostics::default(),
        }
    }
}
