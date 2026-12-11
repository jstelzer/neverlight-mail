//! The setup form: applying its messages, submitting it (writing the
//! account), and finishing setup by connecting the account.

use cosmic::app::Task;

use neverlight_mail_core::account_identity::{ensure_new, NewAccount};
use neverlight_mail_core::config::{
    new_account_id, AccountCapabilities, AccountConfig, AuthMethod, FileAccountConfig,
    MultiAccountFileConfig,
};
use neverlight_mail_core::setup::{self, FieldId, SetupInput, SetupRequest};

use crate::app::{AccountState, AppModel, ConnectionState, Message, OAuthSetupPhase};

impl AppModel {
    /// Access the setup model, panicking if absent. Only call when you've
    /// already checked `self.setup_model.is_some()`.
    pub(super) fn setup(&self) -> &setup::SetupModel {
        self.setup_model.as_ref().expect("setup_model is None")
    }
    pub(super) fn setup_mut(&mut self) -> &mut setup::SetupModel {
        self.setup_model.as_mut().expect("setup_model is None")
    }

    pub(in crate::app) fn handle_setup(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SetupLabelChanged(v) => {
                self.setup_mut()
                    .update(SetupInput::SetField(FieldId::Label, v));
            }
            Message::SetupJmapUrlChanged(v) => {
                self.setup_mut()
                    .update(SetupInput::SetField(FieldId::JmapUrl, v));
            }
            Message::SetupUsernameChanged(v) => {
                self.setup_mut()
                    .update(SetupInput::SetField(FieldId::Username, v));
            }
            Message::SetupTokenChanged(v) => {
                self.setup_mut()
                    .update(SetupInput::SetField(FieldId::Token, v));
            }
            Message::SetupPasswordVisibilityToggled => {
                self.setup_password_visible = !self.setup_password_visible;
            }
            Message::SetupEmailAddressesChanged(v) => {
                self.setup_mut()
                    .update(SetupInput::SetField(FieldId::Email, v));
            }

            Message::SetupSubmit => {
                return self.handle_setup_submit();
            }

            Message::SetupCancel => {
                self.setup_model = None;
                self.oauth_phase = OAuthSetupPhase::Inactive;
                self.oauth_error = None;
                if self.accounts.is_empty() {
                    self.status_message = "Not connected — no cached data".into();
                } else {
                    let total_folders: usize = self.accounts.iter().map(|a| a.folders.len()).sum();
                    self.status_message = format!("{} folders (offline)", total_folders);
                }
            }

            // OAuth: single-shot flow (discover → register → browser → exchange)
            Message::SetupOAuthStart => {
                return self.handle_oauth_start();
            }
            Message::SetupOAuthTokensReceived(result) => {
                return self.handle_oauth_tokens_received(result);
            }

            _ => {}
        }
        Task::none()
    }

    pub(super) fn handle_setup_submit(&mut self) -> Task<Message> {
        let is_token_only = matches!(self.setup().request, SetupRequest::TokenOnly { .. });

        if is_token_only {
            if self.setup().token.is_empty() {
                self.setup_mut().error = Some("API token is required".into());
                return Task::none();
            }
        } else if let Some(err) = self.setup().validate() {
            self.setup_mut().error = Some(err);
            return Task::none();
        }

        let jmap_url = self.setup().jmap_url.trim().to_string();
        let username = self.setup().username.trim().to_string();
        let token = self.setup().token.clone();
        let label = if self.setup().label.trim().is_empty() {
            username.clone()
        } else {
            self.setup().label.trim().to_string()
        };

        let email_addresses = setup::parse_email_list(&self.setup().email);
        let mut multi = MultiAccountFileConfig::load()
            .ok()
            .flatten()
            .unwrap_or_default();

        let account_id = match &self.setup().request {
            SetupRequest::Edit { account_id }
            | SetupRequest::TokenOnly { account_id, .. }
            | SetupRequest::Reauth { account_id, .. } => account_id.clone(),
            SetupRequest::Full => {
                // Before the token is stored: a refused duplicate stores nothing.
                let new = NewAccount {
                    jmap_url: &jmap_url,
                    username: &username,
                    identity: None,
                };
                if let Err(e) = ensure_new(&multi.accounts, &new) {
                    self.setup_mut().error = Some(e);
                    return Task::none();
                }
                new_account_id()
            }
        };

        // An edited account keeps its credential, history sync and identity.
        let existing = multi.accounts.iter().find(|a| a.id == account_id);
        let history_sync = existing.map(|a| a.history_sync).unwrap_or_default();
        let token_backend = match existing {
            Some(a) if !is_token_only && token.is_empty() => a.auth.clone(),
            _ => setup::store_token(&username, &jmap_url, &token),
        };
        let fac = FileAccountConfig {
            id: account_id.clone(),
            label: label.clone(),
            jmap_url: jmap_url.clone(),
            username: username.clone(),
            auth: token_backend,
            email_addresses: email_addresses.clone(),
            capabilities: AccountCapabilities::default(),
            history_sync,
            server_identity: existing.and_then(|a| a.server_identity.clone()),
        };

        if let Some(pos) = multi.accounts.iter().position(|a| a.id == account_id) {
            multi.accounts[pos] = fac;
        } else {
            multi.accounts.push(fac);
        }
        if let Err(e) = multi.save() {
            log::error!("Failed to save config: {}", e);
            self.setup_mut().error = Some(format!("Failed to save config: {e}"));
            return Task::none();
        }

        let account_config = AccountConfig {
            id: account_id.clone(),
            label: label.clone(),
            jmap_url,
            username,
            auth: AuthMethod::AppPassword { token },
            email_addresses,
            capabilities: AccountCapabilities::default(),
            history_sync,
        };

        self.finalize_setup(account_id, label, account_config)
    }

    /// Shared setup finalization: update AccountState, close dialog, start connecting.
    pub(super) fn finalize_setup(
        &mut self,
        account_id: String,
        label: String,
        account_config: AccountConfig,
    ) -> Task<Message> {
        let connect_config = account_config.clone();

        if let Some(idx) = self.account_index(&account_id) {
            self.accounts[idx].config = account_config;
            self.accounts[idx].conn_state = ConnectionState::Connecting;
            self.accounts[idx].client = None;
        } else {
            let mut acct = AccountState::new(account_config);
            acct.conn_state = ConnectionState::Connecting;
            self.accounts.push(acct);
        }

        self.setup_model = None;
        self.status_message = format!("{}: Connecting...", label);

        crate::app::connect_account(connect_config, account_id)
    }
}
