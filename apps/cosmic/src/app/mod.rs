mod accounts;
mod actions;
mod backfill;
mod body;
mod compose;
pub(crate) mod contacts;
mod drafts;
pub(crate) mod folders;
mod init;
mod layout;
mod mailto;
pub(crate) mod masked_email;
mod navigation;
mod notify;
pub(crate) mod original;
mod outbox;
pub(crate) mod rules;
pub(crate) mod search;
mod settings;
mod setup;
mod subscriptions;
mod sync;
mod sync_apply;
pub(crate) mod trusted;
mod types;
mod vacation;
mod view;
mod watch;

pub use contacts::{BookDialog, ContactsMsg, ContactsSyncing, RecipientField, Suggestions};
pub use drafts::DraftMsg;
pub use folders::FolderMsg;
pub use mailto::Flags;
pub use masked_email::{MaskedEmails, MaskedMsg};
pub use navigation::{KeyHelp, Triage};
pub use original::OriginalMsg;
pub use outbox::{Outbox, OutboxMsg};
pub use rules::RulesMsg;
pub use settings::{SettingsDialog, SettingsMsg};
pub use trusted::{InlineOriginal, InlineOriginals, TrustMsg};
pub use types::*;
pub use vacation::{AutoReplyMsg, AutoReplyState};

use init::connect_account;

use cosmic::Element;
use cosmic::app::{Core, Task};
use cosmic::iced::Subscription;
use cosmic::widget::pane_grid;
use neverlight_mail_core::policy::Finish;

impl cosmic::Application for AppModel {
    type Executor = cosmic::executor::Default;
    type Flags = Flags;
    type Message = Message;

    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, flags: Self::Flags) -> (Self, Task<Self::Message>) {
        let (mut app, task) = AppModel::new(core);
        app.start_with(flags);
        app.deliver_pending_mailto();
        (app, task)
    }

    /// Another launch, with a `mailto:` link (#330).
    #[cfg(target_os = "linux")]
    fn dbus_activation(&mut self, msg: cosmic::dbus_activation::Message) -> Task<Self::Message> {
        self.activated(msg);
        self.deliver_pending_mailto();
        Task::none()
    }

    fn dialog(&self) -> Option<Element<'_, Self::Message>> {
        self.dialog_view()
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        self.subscriptions()
    }

    fn view(&self) -> Element<'_, Self::Message> {
        self.main_view()
    }

    fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
        let task = self.route(message);
        // A waiting mail link opens once nothing is in the way (#330).
        self.deliver_pending_mailto();
        task
    }
}

impl AppModel {
    fn route(&mut self, message: Message) -> Task<Message> {
        match message {
            // Compose
            Message::ComposeNew
            | Message::ComposeReply(_)
            | Message::ComposeForward
            | Message::ComposeAccountChanged(_)
            | Message::ComposeFromChanged(_)
            | Message::ComposeToChanged(_)
            | Message::ComposeSubjectChanged(_)
            | Message::ComposeBodyAction(_)
            | Message::ComposeAttach
            | Message::ComposeAttachLoaded(_)
            | Message::ComposeRemoveAttachment(_)
            | Message::ComposeFilesDropped(_)
            | Message::ComposeDragEnter
            | Message::ComposeDragLeave
            | Message::ComposeSend
            | Message::ComposeCancel => self.handle_compose(message),
            Message::Draft(m) => self.handle_draft(m),
            Message::Outbox(m) => self.handle_outbox(m),
            Message::AutoReply(m) => self.handle_auto_reply(m),
            Message::Settings(m) => self.handle_settings(m),
            Message::NoticeSent(result) => {
                self.notice_sent(result);
                Task::none()
            }
            Message::MaskedEmail(m) => self.handle_masked_email(m),
            Message::Contacts(m) => self.handle_contacts(m),
            Message::Original(m) => self.handle_original(m),
            Message::Trust(m) => self.handle_trust(m),
            Message::Folder(m) => self.handle_folder(m),
            Message::Rules(m) => self.handle_rules(m),
            #[cfg(target_os = "linux")]
            Message::ComposeFileTransfer(_) | Message::ComposeFileTransferResolved(_) => {
                self.handle_compose(message)
            }

            // Setup
            Message::SetupLabelChanged(_)
            | Message::SetupJmapUrlChanged(_)
            | Message::SetupUsernameChanged(_)
            | Message::SetupTokenChanged(_)
            | Message::SetupPasswordVisibilityToggled
            | Message::SetupEmailAddressesChanged(_)
            | Message::SetupSubmit
            | Message::SetupBack
            | Message::SetupCancel
            | Message::SetupVerified(_)
            | Message::SetupReauthVerified(_)
            | Message::SetupOAuthStart
            | Message::SetupOAuthSignedIn(_) => self.handle_setup(message),

            // Account management
            Message::AccountAdd
            | Message::AccountEdit(_)
            | Message::RequestDeleteAccount(_)
            | Message::ConfirmDeleteAccount
            | Message::CancelDeleteAccount
            | Message::ToggleAccountCollapse(_) => self.handle_account_management(message),

            // Sync / connection / folder selection
            Message::AccountConnected { .. }
            | Message::CachedFoldersLoaded { .. }
            | Message::ThreadsLoaded { .. }
            | Message::SyncFoldersComplete { .. }
            | Message::SyncMessagesComplete { .. }
            | Message::SelectFolder(_, _)
            | Message::LoadMoreThreads
            | Message::ForceReconnect(_)
            | Message::Refresh(_)
            | Message::RefreshWatchdog(_) => self.handle_sync(message),

            // Body / attachment viewing
            Message::OpenThread(_)
            | Message::ConversationLoaded { .. }
            | Message::ConversationBodyLoaded { .. }
            | Message::SetActiveConversation(_)
            | Message::SaveConversationAttachment { .. }
            | Message::LinkClicked(_)
            | Message::CopyBody
            | Message::ToggleSelectableView
            | Message::ConversationBodyAction { .. }
            | Message::SaveAttachmentComplete(_) => self.handle_body(message),

            // Flag / move actions
            Message::ToggleRead(_)
            | Message::ToggleStar(_)
            | Message::Delete(_)
            | Message::AutoMarkRead(_)
            | Message::Trash(_)
            | Message::Archive(_)
            | Message::RunFlagIntent(_)
            | Message::RunMoveIntent(_)
            | Message::DragThreadToFolder { .. }
            | Message::FolderDragEnter(_)
            | Message::FolderDragLeave
            | Message::FlagOpComplete { .. }
            | Message::MoveOpComplete { .. } => self.handle_actions(message),

            // Keyboard navigation
            // Esc closes the list of keys before it clears a search.
            // Esc closes the folder or the original's dialog first.
            Message::SearchClear if self.folder_dialog.is_some() => {
                self.close_folder_dialog();
                Task::none()
            }
            Message::SearchClear if self.original.as_ref().is_some_and(|s| s.in_dialog()) => {
                self.original = None;
                Task::none()
            }
            Message::SearchClear if self.key_help == KeyHelp::Shown => {
                self.key_help = KeyHelp::Hidden;
                Task::none()
            }
            Message::SelectionUp
            | Message::SelectionDown
            | Message::ActivateSelection
            | Message::Triage(_)
            | Message::ToggleKeyHelp => self.handle_navigation(message),

            // Search
            Message::SearchActivate
            | Message::SearchQueryChanged(_)
            | Message::SearchExecute
            | Message::SearchCacheLoaded { .. }
            | Message::SearchServerLoaded { .. }
            | Message::SearchOrderChosen(_)
            | Message::SearchTakeSuggestion
            | Message::SearchMore
            | Message::SearchClear => self.handle_search(message),

            // EventSource push events
            Message::PushStateChanged(_)
            | Message::PushReconnect(..)
            | Message::PushPoll(..)
            | Message::PollTick
            | Message::SyncRetry(..) => self.handle_watch(message),

            // Pane layout
            Message::PaneResized(pane_grid::ResizeEvent { split, ratio }) => {
                self.panes.resize(split, ratio);
                self.save_layout();
                Task::none()
            }
            Message::ToggleDiagnostics => {
                self.diagnostics_collapsed = !self.diagnostics_collapsed;
                Task::none()
            }
            Message::Noop => Task::none(),
        }
    }
}

impl AppModel {
    pub(super) fn clear_error_surface(&mut self) {
        self.error_surface = None;
    }

    /// End the running refresh and resume history sync. `RunQueued`: a
    /// refresh was asked for while it ran, so run one now.
    pub(super) fn finish_refresh(&mut self) -> Finish {
        let finish = match self.refresh_gate.running() {
            Some(ticket) => self.refresh_gate.finish(ticket),
            None => Finish::Stale,
        };
        for acct in &self.accounts {
            acct.backfill_pause
                .store(false, std::sync::atomic::Ordering::Relaxed);
        }
        finish
    }

    pub(super) fn set_status_error(&mut self, message: String) {
        self.error_surface = Some(ErrorSurface::Status {
            message: message.clone(),
        });
        self.status_message = message;
        self.phase = Phase::Error;
    }

    pub(super) fn set_recoverable_action_error(&mut self, error: RecoverableActionError) {
        self.status_message = error.message.clone();
        self.error_surface = Some(ErrorSurface::RecoverableAction(error));
    }

    pub(super) fn set_window_title(&self, title: String) -> cosmic::app::Task<Message> {
        self.core.set_title(self.core.main_window_id(), title)
    }

    /// Dispatch a message through the update loop (for recursive calls from handlers).
    pub(super) fn dispatch(&mut self, message: Message) -> Task<Message> {
        <Self as cosmic::Application>::update(self, message)
    }
}
