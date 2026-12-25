//! Starting the app: open the cache, restore the pane layout, build the
//! model, then load each account's cached folders and connect it (or open
//! setup when there is no usable account).

use std::collections::{HashMap, HashSet};

use cosmic::app::{Core, Task};
use cosmic::widget::{pane_grid, text_editor};

use neverlight_mail_core::config::{AccountConfig, ConfigNeedsInput, LayoutConfig};
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::session::JmapSession;
use neverlight_mail_core::setup::SetupModel;
use neverlight_mail_core::store::CacheHandle;

use crate::ui::compose_dialog::ComposeMode;

use super::*;

/// Connect to an account via JMAP session discovery.
pub(super) fn connect_account(config: AccountConfig, account_id: String) -> Task<Message> {
    let label = config.label.clone();
    log::info!("[{}] Connecting via JMAP (account={})", label, account_id);
    cosmic::task::future(async move {
        let result = JmapSession::connect(&config)
            .await
            .map(|(_session, client)| client)
            .map_err(Failure::from)
            .inspect_err(|e| log::error!("[{label}] JMAP connect failed: {e}"));
        Message::AccountConnected { account_id, result }
    })
}

impl AppModel {
    /// The model and its first tasks, for `Application::init`.
    pub(super) fn new(core: Core) -> (Self, Task<Message>) {
        // Open cache synchronously (just opens a file, fast)
        let cache = match CacheHandle::open("cosmic") {
            Ok(c) => {
                log::info!("Cache opened successfully");
                Some(c)
            }
            Err(e) => {
                log::warn!("Failed to open cache, running without: {}", e);
                None
            }
        };

        let mut app = AppModel::build(core, cache.clone(), &LayoutConfig::load());
        app.prefs = neverlight_mail_core::config::ClientPrefs::load(
            neverlight_mail_core::config::Client::Cosmic,
        );
        let title_task = app.set_window_title("Nevermail".into());
        let mut tasks = vec![title_task];
        if let Some(cache) = cache.clone() {
            tasks.push(cosmic::task::future(async move {
                neverlight_mail_core::config::finish_removals(&cache).await;
                Message::Noop
            }));
        }

        // Resolve config: env → file+keyring → show dialog
        match neverlight_mail_core::config::resolve_all_accounts() {
            Ok(account_configs) => {
                for ac in account_configs {
                    let account_id = ac.id.clone();
                    let mut acct = AccountState::new(ac.clone());
                    acct.conn_state = ConnectionState::Connecting;
                    app.accounts.push(acct);

                    // Load cached folders for this account
                    if let Some(cache) = cache.clone() {
                        let aid = account_id.clone();
                        tasks.push(cosmic::task::future(async move {
                            let result = cache.load_folders(aid.clone()).await;
                            Message::CachedFoldersLoaded {
                                account_id: aid,
                                result: result.map_err(|e| e.to_string()),
                            }
                        }));
                    }

                    let aid = account_id.clone();
                    tasks.push(connect_account(ac, aid));
                }
                if app.accounts.is_empty() {
                    app.setup_model =
                        Some(SetupModel::from_config_needs(&ConfigNeedsInput::FullSetup));
                    app.status_message = "Setup required — enter your account details".into();
                }
            }
            Err(ref needs) => {
                let status = match needs {
                    ConfigNeedsInput::FullSetup => "Setup required — enter your account details",
                    ConfigNeedsInput::TokenOnly { .. } => "API token required",
                    ConfigNeedsInput::OAuthReauth { .. } => {
                        "Authorization expired — re-authorize to reconnect"
                    }
                    ConfigNeedsInput::ConfirmMailbox(_) => "Is this your mailbox?",
                };
                app.setup_model = Some(SetupModel::from_config_needs(needs));
                app.status_message = status.into();
            }
        }

        (app, cosmic::task::batch(tasks))
    }
    /// The model with no account and nothing started, on `cache` and
    /// `layout`: what `new` starts from, and what tests build.
    pub(super) fn build(core: Core, cache: Option<CacheHandle>, layout: &LayoutConfig) -> Self {
        let pane_config = pane_grid::Configuration::Split {
            axis: pane_grid::Axis::Vertical,
            ratio: layout.sidebar_ratio,
            a: Box::new(pane_grid::Configuration::Pane(PaneKind::Sidebar)),
            b: Box::new(pane_grid::Configuration::Split {
                axis: pane_grid::Axis::Vertical,
                ratio: layout.list_ratio,
                a: Box::new(pane_grid::Configuration::Pane(PaneKind::MessageList)),
                b: Box::new(pane_grid::Configuration::Pane(PaneKind::MessageView)),
            }),
        };
        let panes = pane_grid::State::with_configuration(pane_config);

        AppModel {
            core,
            accounts: Vec::new(),
            active_account: None,
            cache,
            selected_folder: None,
            selected_mailbox_id: None,
            selected_folder_evicted: false,
            threads: Vec::new(),
            selected_thread: None,
            list_end: ListEnd::End,
            preview_selectable: false,
            conversation: Vec::new(),
            conversation_editors: Vec::new(),
            active_conversation_id: None,
            pending_move_restore: HashMap::new(),
            pending_flag_epochs: HashMap::new(),
            pending_move_epochs: HashMap::new(),
            folder_abort: None,
            message_abort: None,
            body_abort: None,
            status_message: "Starting up...".into(),
            error_surface: None,
            phase: Phase::Loading,
            folder_epoch: 0,
            message_epoch: 0,
            refresh_epoch: 0,
            mutation_epoch: 0,
            flag_epoch: 0,
            body_epoch: 0,
            refresh_gate: neverlight_mail_core::policy::RefreshGate::new(),
            refresh_accounts_outstanding: HashSet::new(),
            refresh_pending_after_sync: false,
            mutation_in_flight_accounts: HashSet::new(),
            flag_in_flight_accounts: HashSet::new(),
            pending_move_intents: HashMap::new(),
            pending_flag_intents: HashMap::new(),
            stale_apply_drop_count: 0,
            toc_drift_count: 0,
            postcondition_failure_count: 0,
            refresh_stuck_count: 0,
            reconnect_count: 0,
            last_sync_at: None,
            last_refresh_at: None,

            search_phase: SearchPhase::Inactive,
            search: Default::default(),

            compose_phase: ComposePhase::Closed,
            compose_mode: ComposeMode::New,
            compose_account: 0,
            compose_from: 0,
            compose_to: String::new(),
            compose_subject: String::new(),
            compose_body: text_editor::Content::new(),
            compose_in_reply_to: None,
            compose_references: None,
            compose_responds_to: None,
            compose_attachments: Vec::new(),
            compose_error: None,
            compose_drag_hover: false,
            compose_suggestions: Default::default(),
            compose_draft: Default::default(),
            outbox: Default::default(),
            original: None,
            original_sessions: 0,
            inline: Default::default(),
            pending_mailto: None,
            key_help: Default::default(),
            compose_account_labels: Vec::new(),
            compose_cached_from: Vec::new(),

            setup_model: None,
            auto_reply: None,
            masked_dialog: None,
            contacts_dialog: None,
            folder_dialog: None,
            reauth_reason: Default::default(),
            setup_password_visible: false,
            confirm_delete_account_id: None,
            oauth_phase: OAuthSetupPhase::Inactive,

            folder_drag_target: None,
            auto_read_suppressed: false,
            prefs: Default::default(),
            settings_dialog: Default::default(),
            rules: Default::default(),

            panes,
            diagnostics_collapsed: true,
        }
    }
}
