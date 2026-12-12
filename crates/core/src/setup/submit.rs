//! Submitting the form: storing the credential and writing the account to
//! the config file, for each kind of request.

use super::form::{SetupOutcome, SetupTransition};
use super::model::SetupModel;
use super::request::SetupRequest;
use super::validate::parse_email_list;
use crate::engine::account_identity::{NewAccount, ensure_new};
use crate::engine::config::{
    AccountCapabilities, FileAccountConfig, MultiAccountFileConfig, PasswordBackend, new_account_id,
};
use crate::engine::keyring;

impl SetupModel {
    pub(super) fn try_submit(&mut self) -> SetupTransition {
        match &self.request {
            SetupRequest::TokenOnly {
                account_id,
                jmap_url,
                username,
                ..
            } => {
                if self.token.is_empty() {
                    self.error = Some("API token is required".into());
                    return SetupTransition::Continue;
                }

                let token_backend = store_token(username, jmap_url, &self.token);

                let mut multi = match MultiAccountFileConfig::load() {
                    Ok(Some(m)) => m,
                    _ => {
                        self.error = Some("Could not load existing config".into());
                        return SetupTransition::Continue;
                    }
                };
                match multi.accounts.iter_mut().find(|a| a.id == *account_id) {
                    Some(acct) => acct.auth = token_backend,
                    None => {
                        self.error = Some("Account not found in config".into());
                        return SetupTransition::Continue;
                    }
                }
                if let Err(e) = multi.save() {
                    self.error = Some(format!("Failed to save config: {e}"));
                    return SetupTransition::Continue;
                }
                SetupTransition::Finished(SetupOutcome::Configured)
            }

            SetupRequest::Full => {
                if let Some(err) = self.validate() {
                    self.error = Some(err);
                    return SetupTransition::Continue;
                }

                let jmap_url = self.jmap_url.trim().to_string();
                let username = self.username.trim().to_string();
                let email_addresses = parse_email_list(&self.email);
                let label = if self.label.trim().is_empty() {
                    username.clone()
                } else {
                    self.label.trim().to_string()
                };
                let mut multi = MultiAccountFileConfig::load()
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                // Before the token is stored: a refused duplicate stores nothing.
                let new = NewAccount {
                    jmap_url: &jmap_url,
                    username: &username,
                    identity: None,
                };
                if let Err(e) = ensure_new(&multi.accounts, &new) {
                    self.error = Some(e);
                    return SetupTransition::Continue;
                }
                let fac = FileAccountConfig {
                    id: new_account_id(),
                    label,
                    auth: store_token(&username, &jmap_url, &self.token),
                    jmap_url,
                    username,
                    email_addresses,
                    capabilities: AccountCapabilities::default(),
                    history_sync: self.history_sync,
                    server_identity: None,
                };
                multi.accounts.push(fac);
                if let Err(e) = multi.save() {
                    self.error = Some(format!("Failed to save config: {e}"));
                    return SetupTransition::Continue;
                }
                SetupTransition::Finished(SetupOutcome::Configured)
            }

            SetupRequest::Edit { account_id } => {
                let jmap_url = self.jmap_url.trim().to_string();
                let username = self.username.trim().to_string();
                let email_addresses = parse_email_list(&self.email);

                let mut multi = MultiAccountFileConfig::load()
                    .ok()
                    .flatten()
                    .unwrap_or_default();

                let existing = match multi.accounts.iter().find(|a| a.id == *account_id) {
                    Some(a) => a,
                    None => {
                        self.error = Some("Account not found in config".into());
                        return SetupTransition::Continue;
                    }
                };

                if let Some(err) = self.validate_edit(existing, &jmap_url, &username) {
                    self.error = Some(err);
                    return SetupTransition::Continue;
                }

                let label = [
                    self.label.trim(),
                    username.as_str(),
                    existing.label.as_str(),
                ]
                .into_iter()
                .find(|l| !l.is_empty())
                .unwrap_or_default()
                .to_string();
                let token_backend = if self.token.is_empty() {
                    existing.auth.clone()
                } else {
                    store_token(&username, &jmap_url, &self.token)
                };

                let fac = FileAccountConfig {
                    id: account_id.clone(),
                    label,
                    jmap_url,
                    username,
                    auth: token_backend,
                    email_addresses,
                    capabilities: existing.capabilities.clone(),
                    history_sync: self.history_sync,
                    server_identity: existing.server_identity.clone(),
                };

                if let Some(pos) = multi.accounts.iter().position(|a| a.id == *account_id) {
                    multi.accounts[pos] = fac;
                } else {
                    multi.accounts.push(fac);
                }
                if let Err(e) = multi.save() {
                    self.error = Some(format!("Failed to save config: {e}"));
                    return SetupTransition::Continue;
                }
                SetupTransition::Finished(SetupOutcome::Configured)
            }

            SetupRequest::Reauth { .. } => {
                // Reauth is driven by the frontend's OAuth flow, not the form.
                // Submit is a no-op; the frontend should trigger OAuth and call
                // `complete_reauth()` with the new tokens.
                self.error = Some("Use the browser sign-in button to re-authorize".into());
                SetupTransition::Continue
            }
        }
    }
}

/// Store a token in keyring, fall back to plaintext.
pub fn store_token(username: &str, jmap_url: &str, token: &str) -> PasswordBackend {
    match keyring::set_password(username, jmap_url, token) {
        Ok(()) => {
            log::info!("Token stored in keyring for {}@{}", username, jmap_url);
            PasswordBackend::Keyring
        }
        Err(e) => {
            log::warn!("Keyring unavailable ({}), using plaintext", e);
            PasswordBackend::Plaintext {
                value: token.to_string(),
            }
        }
    }
}
