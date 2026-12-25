//! The setup form: its messages go to core's setup model, and what it asks
//! for (sign in, finish) is done here; a saved account connects.

use cosmic::app::Task;

use neverlight_mail_core::config::{self, AccountConfig};
use neverlight_mail_core::setup::{self, FieldId, SetupInput, SetupOutcome, SetupTransition};

use crate::app::masked_email::ReauthReason;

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
        let input = match message {
            Message::SetupLabelChanged(v) => SetupInput::SetField(FieldId::Label, v),
            Message::SetupJmapUrlChanged(v) => SetupInput::SetField(FieldId::JmapUrl, v),
            Message::SetupUsernameChanged(v) => SetupInput::SetField(FieldId::Username, v),
            Message::SetupTokenChanged(v) => SetupInput::SetField(FieldId::Token, v),
            Message::SetupEmailAddressesChanged(v) => SetupInput::SetField(FieldId::Email, v),
            Message::SetupPasswordVisibilityToggled => {
                self.setup_password_visible = !self.setup_password_visible;
                return Task::none();
            }
            Message::SetupSubmit => SetupInput::Submit,
            Message::SetupBack => SetupInput::Back,
            Message::SetupVerified(result) => SetupInput::Verified(result),
            Message::SetupReauthVerified(result) => SetupInput::ReauthVerified(result),
            Message::SetupCancel => SetupInput::Cancel,
            Message::SetupOAuthStart => return self.handle_oauth_start(),
            Message::SetupOAuthSignedIn(result) => {
                self.oauth_phase = OAuthSetupPhase::Inactive;
                match result {
                    Ok(grant) => SetupInput::OAuthSignedIn(grant),
                    Err(e) => {
                        log::error!("Browser sign-in failed: {e}");
                        self.setup_mut().error = Some(format!("Browser sign-in failed: {e}"));
                        return Task::none();
                    }
                }
            }
            _ => return Task::none(),
        };
        let Some(model) = self.setup_model.as_mut() else {
            return Task::none();
        };
        let transition = model.update(input);
        self.follow_setup(transition)
    }

    /// Do what the setup model asked: sign in (core `setup::verify`, its
    /// answer comes back as `SetupVerified`), or finish.
    fn follow_setup(&mut self, transition: SetupTransition) -> Task<Message> {
        match transition {
            SetupTransition::Continue => Task::none(),
            SetupTransition::Verify(sign_in) => {
                cosmic::task::future(
                    async move { Message::SetupVerified(setup::verify(sign_in).await) },
                )
            }
            SetupTransition::VerifyReauth { account_id, grant } => {
                cosmic::task::future(async move {
                    let result = setup::verify_reauth(&account_id, grant).await;
                    Message::SetupReauthVerified(result)
                })
            }
            SetupTransition::Finished(SetupOutcome::Cancelled) => {
                self.setup_model = None;
                self.reauth_reason = ReauthReason::Expired;
                self.oauth_phase = OAuthSetupPhase::Inactive;
                if self.accounts.is_empty() {
                    self.status_message = "Not connected — no cached data".into();
                } else {
                    let total_folders: usize = self.accounts.iter().map(|a| a.folders.len()).sum();
                    self.status_message = format!("{} folders (offline)", total_folders);
                }
                Task::none()
            }
            SetupTransition::Finished(SetupOutcome::Configured { account_id }) => {
                // The saved account, as every app reads it.
                let account = config::resolve_all_accounts()
                    .ok()
                    .and_then(|all| all.into_iter().find(|a| a.id == account_id));
                let Some(account) = account else {
                    self.setup_mut().error =
                        Some("The account was saved but couldn't be read back".into());
                    return Task::none();
                };
                self.oauth_phase = OAuthSetupPhase::Inactive;
                self.reauth_reason = ReauthReason::Expired;
                let label = account.label.clone();
                self.finalize_setup(account_id, label, account)
            }
        }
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
