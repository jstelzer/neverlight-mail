//! The message enum every update goes through.

use super::*;

use cosmic::widget::{markdown, pane_grid, text_editor};

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::config::AccountId;
use neverlight_mail_core::email::SearchPage;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::{
    AttachmentData, Folder, MessageSummary, PageEnd, ThreadEmail, ThreadSummary,
};
use neverlight_mail_core::policy::{RefreshTicket, RetryTicket, Urgency};
use neverlight_mail_core::search::Suggestion;
use neverlight_mail_core::setup::{OAuthGrant, Verified, VerifiedReauth, VerifyError};

use crate::dnd_models::DraggedFiles;

#[derive(Debug, Clone)]
pub enum Message {
    AccountConnected {
        account_id: AccountId,
        result: Result<JmapClient, neverlight_mail_core::error::Failure>,
    },

    SelectFolder(usize, usize), // (account_idx, folder_idx)

    /// Select a list row and open its conversation.
    OpenThread(usize),
    LinkClicked(markdown::Uri),
    CopyBody,
    ToggleSelectableView,
    ConversationBodyAction {
        index: usize,
        action: text_editor::Action,
    },

    SaveAttachmentComplete(Result<String, String>),

    ConversationLoaded {
        account_id: AccountId,
        thread_id: String,
        epoch: u64,
        source: ConversationSource,
        result: Result<Vec<MessageSummary>, Failure>,
    },
    ConversationBodyLoaded {
        account_id: AccountId,
        thread_id: String,
        email_id: String,
        epoch: u64,
        result: Result<(String, String, Vec<AttachmentData>), BodyError>,
    },
    SetActiveConversation(String),
    SaveConversationAttachment {
        email_id: String,
        index: usize,
    },

    // Cache-first messages
    CachedFoldersLoaded {
        account_id: AccountId,
        result: Result<Vec<Folder>, String>,
    },
    /// A page of the thread list, from the cache or (for `After`) via
    /// `threads_page`.
    ThreadsLoaded {
        account_id: AccountId,
        mailbox_id: String,
        load: ListLoad,
        epoch: u64,
        result: Result<(Vec<ThreadSummary>, PageEnd), Failure>,
    },
    SyncFoldersComplete {
        account_id: AccountId,
        epoch: u64,
        result: Result<Vec<Folder>, Failure>,
    },
    /// Delta sync then the first page: authoritative.
    SyncMessagesComplete {
        account_id: AccountId,
        mailbox_id: String,
        epoch: u64,
        /// What the sorting rules couldn't do to the mail this sync found
        /// (#339), shown even when the page is stale.
        sorted: Vec<String>,
        result: Result<(Vec<ThreadSummary>, PageEnd), Failure>,
    },
    LoadMoreThreads,

    // Flag/move actions
    ToggleRead(usize),
    ToggleStar(usize),
    Delete(usize),
    Trash(usize),
    Archive(usize),
    RunFlagIntent(PendingFlagIntent),
    RunMoveIntent(PendingMoveIntent),
    FlagOpComplete {
        thread: ThreadIdentity,
        epoch: u64,
        /// The changed emails' previous flags, restored on failure
        rollback: Vec<ThreadEmail>,
        result: Result<(), neverlight_mail_core::error::Failure>,
    },
    MoveOpComplete {
        thread: ThreadIdentity,
        source: MailboxIdentity,
        epoch: u64,
        result: Result<(), neverlight_mail_core::error::Failure>,
    },
    // Keyboard navigation
    SelectionUp,
    SelectionDown,
    ActivateSelection,
    /// A triage key on the selected conversation (#12).
    Triage(crate::app::Triage),
    /// `?`: show or hide the list of keys.
    ToggleKeyHelp,

    // Compose messages
    ComposeNew,
    ComposeReply(neverlight_mail_core::reply::ReplyScope),
    ComposeForward,
    ComposeAccountChanged(usize),
    ComposeFromChanged(usize),
    ComposeToChanged(String),
    ComposeSubjectChanged(String),
    ComposeBodyAction(text_editor::Action),
    ComposeAttach,
    ComposeAttachLoaded(Result<Vec<AttachmentData>, String>),
    ComposeRemoveAttachment(usize),
    ComposeFilesDropped(DraggedFiles),
    /// XDG portal file transfer (Linux only; see the DnD notes in CLAUDE.md).
    #[cfg(target_os = "linux")]
    ComposeFileTransfer(String),
    #[cfg(target_os = "linux")]
    ComposeFileTransferResolved(Result<Vec<String>, String>),
    ComposeDragEnter,
    ComposeDragLeave,
    ComposeSend,
    ComposeCancel,
    Draft(crate::app::drafts::DraftMsg),
    /// The outbox (#11).
    Outbox(crate::app::OutboxMsg),
    /// The auto-reply (#178).
    AutoReply(crate::app::AutoReplyMsg),
    /// The Settings dialog (#325).
    Settings(crate::app::SettingsMsg),
    /// A desktop notice of new mail was sent, or why not (#329).
    NoticeSent(Result<(), String>),
    /// Masked Email (#177).
    MaskedEmail(crate::app::MaskedMsg),
    /// Contacts: compose's suggestions (#179).
    Contacts(crate::app::ContactsMsg),
    /// The original HTML, in the helper's window (#36).
    Original(crate::app::OriginalMsg),
    /// Trusted senders and their originals in the cards (#215).
    Trust(crate::app::TrustMsg),
    /// Creating, renaming, deleting a folder (#331).
    Folder(crate::app::FolderMsg),
    /// The sorting rules: finding, running and editing them (#339).
    Rules(crate::app::RulesMsg),

    /// EventSource push: server state changed, trigger delta sync.
    PushStateChanged(AccountId),
    /// The push watcher stopped (core `push::watch`): the stream was
    /// refused, so reconnect the account.
    PushReconnect(AccountId, String),
    /// The push watcher stopped: no push on this server, so poll.
    PushPoll(AccountId, String),
    /// While any account polls: refresh (routine), and try push again.
    PollTick,
    /// A failed sync's wait is over: refresh (routine), unless the account
    /// synced since (core `SyncRetry`, #146).
    SyncRetry(AccountId, RetryTicket),

    // Search
    SearchActivate,
    SearchQueryChanged(String),
    SearchExecute,
    /// The cache's hits for the query, and "did you mean" if none.
    SearchCacheLoaded {
        epoch: u64,
        result: Result<(Vec<MessageSummary>, Option<Suggestion>), String>,
    },
    /// One account's page of the server's search, or its failure.
    SearchServerLoaded {
        epoch: u64,
        account_id: String,
        result: Result<SearchPage, Failure>,
    },
    /// The results' header: the order, by its place in `search::ORDERS`.
    SearchOrderChosen(usize),
    SearchTakeSuggestion,
    /// "Load more" under the results: each server's next page.
    SearchMore,
    SearchClear,

    // Thread-to-folder drag
    DragThreadToFolder {
        thread: ThreadIdentity,
        source: MailboxIdentity,
        dest: MailboxIdentity,
    },
    FolderDragEnter(usize),
    FolderDragLeave,

    PaneResized(pane_grid::ResizeEvent),
    ToggleDiagnostics,

    /// Auto-mark-read: fires 5s after a conversation is opened (thread ID)
    AutoMarkRead(String),

    ForceReconnect(AccountId),
    /// Refresh every account, if the refresh gate lets it start (#17).
    Refresh(Urgency),
    /// The refresh started with this ticket may be stuck: check it.
    RefreshWatchdog(RefreshTicket),
    Noop,

    // Account management
    AccountAdd,
    AccountEdit(AccountId),
    RequestDeleteAccount(AccountId),
    ConfirmDeleteAccount,
    CancelDeleteAccount,
    ToggleAccountCollapse(usize),

    // Setup dialog messages (JMAP-only: 5 fields)
    SetupLabelChanged(String),
    SetupJmapUrlChanged(String),
    SetupUsernameChanged(String),
    SetupTokenChanged(String),
    SetupEmailAddressesChanged(String),
    SetupPasswordVisibilityToggled,
    SetupSubmit,
    /// From a new account's confirm step back to signing in.
    SetupBack,
    SetupCancel,
    /// What core's `setup::verify` said about a new account.
    SetupVerified(Result<Verified, VerifyError>),
    SetupReauthVerified(Result<VerifiedReauth, VerifyError>),

    // Browser sign-in (OAuth): discover, register, browser, exchange
    SetupOAuthStart,
    SetupOAuthSignedIn(Result<OAuthGrant, String>),
}
