//! The app model, its pane kinds, and the app ID.

use super::*;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

use cosmic::app::Core;
use cosmic::widget::{pane_grid, text_editor};
use futures::future::AbortHandle;

use neverlight_mail_core::config::AccountId;
use neverlight_mail_core::drafts::RespondsTo;
use neverlight_mail_core::models::{AttachmentData, ThreadSummary};
use neverlight_mail_core::policy::RefreshGate;
use neverlight_mail_core::setup::SetupModel;
use neverlight_mail_core::store::CacheHandle;

use crate::ui::compose_dialog::ComposeMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneKind {
    Sidebar,
    MessageList,
    MessageView,
}

pub(crate) const APP_ID: &str = "com.neverlight.email";

pub struct AppModel {
    pub(crate) core: Core,

    // Multi-account state
    pub(in crate::app) accounts: Vec<AccountState>,
    pub(in crate::app) active_account: Option<usize>,

    pub(in crate::app) cache: Option<CacheHandle>,

    pub(in crate::app) selected_folder: Option<usize>,
    pub(in crate::app) selected_mailbox_id: Option<String>,
    pub(in crate::app) selected_folder_evicted: bool,

    /// The list: one row per thread (or per hit, for search results).
    pub(in crate::app) threads: Vec<ThreadSummary>,
    pub(in crate::app) selected_thread: Option<usize>,
    pub(in crate::app) list_end: ListEnd,

    /// Show bodies as selectable plain text instead of rendered markdown.
    pub(in crate::app) preview_selectable: bool,

    /// Conversation view: all messages in the selected thread, bodies loading progressively.
    pub(in crate::app) conversation: Vec<ConversationEntry>,
    /// Selectable text editor contents, parallel to `conversation` by index.
    pub(in crate::app) conversation_editors: Vec<text_editor::Content>,
    /// The email_id of the "active" message within the conversation (reply/forward target).
    pub(in crate::app) active_conversation_id: Option<String>,

    /// Snapshot of optimistically removed rows for move rollback.
    pub(in crate::app) pending_move_restore: HashMap<ThreadIdentity, crate::app::MovedRow>,
    /// Latest flag operation epoch per row (stale completions are dropped).
    pub(in crate::app) pending_flag_epochs: HashMap<ThreadIdentity, u64>,
    /// Latest move operation epoch per row (stale completions are dropped).
    pub(in crate::app) pending_move_epochs: HashMap<ThreadIdentity, u64>,
    /// Abort handles for true in-flight cancellation of superseded lane operations.
    pub(in crate::app) folder_abort: Option<AbortHandle>,
    pub(in crate::app) message_abort: Option<AbortHandle>,
    pub(in crate::app) body_abort: Option<AbortHandle>,

    pub(in crate::app) status_message: String,
    pub(in crate::app) error_surface: Option<ErrorSurface>,
    pub(in crate::app) phase: Phase,
    /// Monotonic epochs by lane.
    pub(in crate::app) folder_epoch: u64,
    pub(in crate::app) message_epoch: u64,
    pub(in crate::app) refresh_epoch: u64,
    pub(in crate::app) mutation_epoch: u64,
    pub(in crate::app) flag_epoch: u64,
    pub(in crate::app) body_epoch: u64,
    /// The refresh lane: whether a refresh starts, queues or is stuck (core
    /// policy, #17).
    pub(in crate::app) refresh_gate: RefreshGate,
    pub(in crate::app) refresh_accounts_outstanding: HashSet<AccountId>,
    /// Deferred pending refresh: set when a coalesced refresh completes while
    /// a message sync is about to start. The pending refresh is dispatched
    /// after the message sync finishes to avoid epoch races.
    pub(in crate::app) refresh_pending_after_sync: bool,
    pub(in crate::app) mutation_in_flight_accounts: HashSet<AccountId>,
    pub(in crate::app) flag_in_flight_accounts: HashSet<AccountId>,
    pub(in crate::app) pending_move_intents: HashMap<AccountId, PendingMoveIntent>,
    pub(in crate::app) pending_flag_intents: HashMap<AccountId, PendingFlagIntent>,
    /// Diagnostics counters.
    pub(in crate::app) stale_apply_drop_count: u64,
    pub(in crate::app) toc_drift_count: u64,
    pub(in crate::app) postcondition_failure_count: u64,
    pub(in crate::app) refresh_stuck_count: u64,
    pub(in crate::app) reconnect_count: u64,
    /// Timing for diagnostics.
    pub(in crate::app) last_sync_at: Option<Instant>,
    pub(in crate::app) last_refresh_at: Option<Instant>,

    // Search state
    pub(in crate::app) search_phase: SearchPhase,
    /// The query, its order, the merged results (#222).
    pub(in crate::app) search: crate::app::search::SearchState,

    // Compose dialog state
    pub(in crate::app) compose_phase: ComposePhase,
    pub(in crate::app) compose_mode: ComposeMode,
    pub(in crate::app) compose_account: usize,
    pub(in crate::app) compose_from: usize,
    pub(in crate::app) compose_to: String,
    pub(in crate::app) compose_subject: String,
    pub(in crate::app) compose_body: text_editor::Content,
    pub(in crate::app) compose_in_reply_to: Option<String>,
    pub(in crate::app) compose_references: Option<String>,
    /// The message replied to or forwarded, marked when compose is sent.
    pub(in crate::app) compose_responds_to: Option<RespondsTo>,
    pub(in crate::app) compose_attachments: Vec<AttachmentData>,
    pub(in crate::app) compose_error: Option<String>,
    pub(in crate::app) compose_drag_hover: bool,
    /// What To or Cc suggests from the address book (#179).
    pub(in crate::app) compose_suggestions: crate::app::Suggestions,
    pub(in crate::app) compose_draft: crate::app::drafts::ComposeDraft,
    /// Each account's outbox, the one open in the list pane, next drains (#11).
    pub(in crate::app) outbox: crate::app::Outbox,
    // Cached for dialog() lifetime (updated when compose_account changes)
    pub(in crate::app) compose_account_labels: Vec<String>,
    pub(in crate::app) compose_cached_from: Vec<String>,

    // Setup dialog state — core fields live in SetupModel, visibility is local
    pub(in crate::app) setup_model: Option<SetupModel>,
    pub(in crate::app) setup_password_visible: bool,
    pub(in crate::app) confirm_delete_account_id: Option<AccountId>,
    /// The auto-reply dialog, while open (#178).
    pub(in crate::app) auto_reply: Option<crate::app::vacation::AutoReplyDialog>,
    /// The Masked Email dialog, while open (#177).
    pub(in crate::app) masked_dialog: Option<crate::app::masked_email::MaskedDialog>,
    /// The address book dialog, while open (#179).
    pub(in crate::app) contacts_dialog: Option<crate::app::BookDialog>,
    /// The dialog naming or deleting a folder, while open (#331).
    pub(in crate::app) folder_dialog: Option<crate::app::folders::FolderDialog>,
    /// Why the re-authorization dialog is open, for its caption.
    pub(in crate::app) reauth_reason: crate::app::masked_email::ReauthReason,
    pub(in crate::app) oauth_phase: OAuthSetupPhase,

    // DnD state
    pub(in crate::app) folder_drag_target: Option<usize>,

    /// The original showing (#36), in its dialog or the helper's window, and
    /// how many showings there have been (each one's number).
    pub(in crate::app) original: Option<crate::app::original::Showing>,
    pub(in crate::app) original_sessions: u64,
    /// Trusted senders' originals in the conversation's cards (#215).
    pub(in crate::app) inline: crate::app::InlineOriginals,

    /// A `mailto:` link waiting to open compose (#330).
    pub(in crate::app) pending_mailto: Option<neverlight_mail_core::mailto::MailtoRequest>,

    /// The list of keys (`?`, #12).
    pub(in crate::app) key_help: crate::app::KeyHelp,

    /// Auto-mark-read: suppressed when user manually toggles back to unread
    pub(in crate::app) auto_read_suppressed: bool,
    /// COSMIC's own choices (#325, `cosmic.json`): when an opened
    /// conversation is marked read.
    pub(in crate::app) prefs: neverlight_mail_core::config::ClientPrefs,
    pub(in crate::app) settings_dialog: crate::app::SettingsDialog,
    /// The sorting rules: each account's, the ones syncs run, the editor (#339).
    pub(in crate::app) rules: crate::app::rules::SortingRules,

    // Pane layout
    pub(in crate::app) panes: pane_grid::State<PaneKind>,
    pub(in crate::app) diagnostics_collapsed: bool,
}
