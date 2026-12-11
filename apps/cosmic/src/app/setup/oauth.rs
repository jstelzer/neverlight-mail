//! Browser sign-in during setup: start the OAuth flow, and turn the tokens it
//! returns into a saved, connecting account.

use cosmic::app::Task;

use neverlight_mail_core::account_identity::{ensure_new, NewAccount, ServerIdentity};
use neverlight_mail_core::config::{
    new_account_id, AccountCapabilities, AccountConfig, AuthBackend, AuthMethod, FileAccountConfig,
    HistorySync, MultiAccountFileConfig,
};
use neverlight_mail_core::setup::{self, SetupRequest};
use neverlight_mail_oauth::{AppInfo, OAuthRedirectHandler};

use crate::app::{AppModel, Message, OAuthSetupPhase, OAuthTokenResult};

pub(super) fn oauth_account_config(
    account: &FileAccountConfig,
    tokens: OAuthTokenResult,
) -> AccountConfig {
    let mut config = AccountConfig::from_file_account_oauth(
        account,
        tokens.issuer,
        tokens.client_id,
        tokens.token_endpoint,
        tokens.refresh_token,
        tokens.resource,
    );
    if let AuthMethod::OAuth { access_token, .. } = &mut config.auth {
        *access_token = Some(tokens.access_token);
    }
    config
}

impl AppModel {
    /// Start full OAuth flow: discover → register → browser auth → token exchange.
    pub(super) fn handle_oauth_start(&mut self) -> Task<Message> {
        let jmap_url = self.setup().jmap_url.trim().to_string();

        if jmap_url.is_empty() || !jmap_url.starts_with("https://") {
            self.setup_mut().error = Some("JMAP URL required for OAuth discovery".into());
            return Task::none();
        }

        self.oauth_phase = OAuthSetupPhase::Discovering;
        self.oauth_error = None;
        self.setup_mut().error = None;
        // The typed username, when this adds an account (not re-authorizing).
        let adding = match self.setup().request {
            SetupRequest::Full => Some(self.setup().username.trim().to_string()),
            _ => None,
        };

        cosmic::task::future(async move {
            let result: Result<OAuthTokenResult, String> = async {
                // Bind redirect listener first (OS-assigned port)
                let redirect = neverlight_mail_oauth::LocalServerRedirect::bind("Neverlight Mail")
                    .await
                    .map_err(|e| e.to_string())?;

                let app_info = AppInfo {
                    client_name: "Neverlight Mail".into(),
                    client_uri: "https://neverlight.com".into(),
                    software_id: "com.neverlight.email".into(),
                    software_version: env!("CARGO_PKG_VERSION").into(),
                    redirect_uri: redirect.redirect_uri(),
                };

                // Discover + register
                let flow = neverlight_mail_oauth::OAuthFlow::discover_and_register(
                    &jmap_url,
                    &app_info,
                    neverlight_mail_core::session::OAUTH_SCOPE,
                )
                .await
                .map_err(|e| e.to_string())?;

                // Open browser and wait for authorization
                let token_set = flow.authorize(&redirect).await.map_err(|e| e.to_string())?;
                let refresh_token = token_set
                    .refresh_token
                    .ok_or_else(|| "OAuth server did not return a refresh token".to_string())?;

                // Refuse an account that's already configured (#26), before
                // anything is stored. The identity is recorded on connect.
                if let Some(username) = &adding {
                    let token = &token_set.access_token;
                    let identity = ServerIdentity::fetch_with_token(&jmap_url, token)
                        .await
                        .map_err(|e| e.to_string())?;
                    let multi = MultiAccountFileConfig::load()?.unwrap_or_default();
                    let new = NewAccount {
                        jmap_url: &jmap_url,
                        username,
                        identity: Some(&identity),
                    };
                    ensure_new(&multi.accounts, &new)?;
                }

                Ok(OAuthTokenResult {
                    issuer: flow.issuer().to_string(),
                    client_id: flow.client_id().to_string(),
                    token_endpoint: flow.token_endpoint().to_string(),
                    resource: flow.resource().to_string(),
                    access_token: token_set.access_token,
                    refresh_token,
                })
            }
            .await;

            Message::SetupOAuthTokensReceived(result)
        })
    }

    /// Tokens received — save config and connect.
    pub(super) fn handle_oauth_tokens_received(
        &mut self,
        result: Result<OAuthTokenResult, String>,
    ) -> Task<Message> {
        let tokens = match result {
            Ok(t) => t,
            Err(e) => {
                log::error!("OAuth flow failed: {}", e);
                self.oauth_phase = OAuthSetupPhase::Inactive;
                self.oauth_error = Some(e.clone());
                if let Some(m) = self.setup_model.as_mut() {
                    m.error = Some(format!("OAuth failed: {e}"));
                }
                return Task::none();
            }
        };

        let jmap_url = self.setup().jmap_url.trim().to_string();
        let username = self.setup().username.trim().to_string();
        let label = if self.setup().label.trim().is_empty() {
            username.clone()
        } else {
            self.setup().label.trim().to_string()
        };
        let email_addresses = setup::parse_email_list(&self.setup().email);

        let account_id = match &self.setup().request {
            SetupRequest::Edit { account_id }
            | SetupRequest::TokenOnly { account_id, .. }
            | SetupRequest::Reauth { account_id, .. } => account_id.clone(),
            SetupRequest::Full => new_account_id(),
        };

        // Store refresh token in keyring
        let refresh_token_plaintext = match neverlight_mail_core::keyring::set_oauth_refresh(
            &account_id,
            &tokens.refresh_token,
        ) {
            Ok(()) => None,
            Err(e) => {
                log::warn!("Keyring unavailable for OAuth ({}), using plaintext", e);
                Some(tokens.refresh_token.clone())
            }
        };

        // For reauth, preserve existing config fields (capabilities, emails, etc.)
        let mut multi = MultiAccountFileConfig::load()
            .ok()
            .flatten()
            .unwrap_or_default();

        let existing = multi.accounts.iter().find(|a| a.id == account_id);
        let server_identity = existing.and_then(|ex| ex.server_identity.clone());
        let (caps, history_sync, emails_resolved) = if let Some(ex) = existing {
            (
                ex.capabilities.clone(),
                ex.history_sync,
                if email_addresses.is_empty() {
                    ex.email_addresses.clone()
                } else {
                    email_addresses.clone()
                },
            )
        } else {
            (
                AccountCapabilities::default(),
                HistorySync::Off,
                email_addresses.clone(),
            )
        };

        let fac = FileAccountConfig {
            id: account_id.clone(),
            label: label.clone(),
            jmap_url: jmap_url.clone(),
            username: username.clone(),
            auth: AuthBackend::OAuth {
                issuer: tokens.issuer.clone(),
                client_id: tokens.client_id.clone(),
                resource: tokens.resource.clone(),
                token_endpoint: tokens.token_endpoint.clone(),
                refresh_token_plaintext,
            },
            email_addresses: emails_resolved,
            capabilities: caps,
            history_sync,
            server_identity,
        };

        let account_config = oauth_account_config(&fac, tokens);

        if let Some(pos) = multi.accounts.iter().position(|a| a.id == account_id) {
            multi.accounts[pos] = fac;
        } else {
            multi.accounts.push(fac);
        }
        if let Err(e) = multi.save() {
            log::error!("Failed to save OAuth config: {}", e);
            if let Some(m) = self.setup_model.as_mut() {
                m.error = Some(format!("Failed to save config: {e}"));
            }
            return Task::none();
        }

        self.oauth_phase = OAuthSetupPhase::Inactive;
        self.oauth_error = None;
        self.finalize_setup(account_id, label, account_config)
    }
}

#[cfg(test)]
#[path = "oauth_tests.rs"]
mod tests;
