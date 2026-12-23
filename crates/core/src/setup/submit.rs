//! Submitting the form: storing the credential and writing the account to
//! the config file, for each kind of request.

use super::form::{SetupOutcome, SetupTransition};
use super::model::{SetupModel, SetupStep};
use super::request::SetupRequest;
use super::save::{AccountChoices, keep_or_forget, save_new_account};
use super::validate::parse_email_list;
use crate::engine::config::{FileAccountConfig, MultiAccountFileConfig, PasswordBackend};
use crate::engine::keyring::password_key;
use crate::engine::secrets::{APP_PASSWORDS, SecretStore, store_app_password};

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

                let Ok(Some(mut multi)) = MultiAccountFileConfig::load() else {
                    self.error = Some("Could not load existing config".into());
                    return SetupTransition::Continue;
                };
                let mut account = match multi.account_mut(account_id) {
                    Ok(account) => account.clone(),
                    Err(e) => {
                        self.error = Some(e);
                        return SetupTransition::Continue;
                    }
                };
                account.jmap_url = jmap_url.clone();
                account.username = username.clone();
                account.auth = store_token(username, jmap_url, &self.token);
                let saved = keep_or_forget(&account, |multi| {
                    multi.account_mut(account_id)?.auth = account.auth.clone();
                    Ok(())
                });
                if let Err(e) = saved {
                    self.error = Some(e);
                    return SetupTransition::Continue;
                }
                SetupTransition::Finished(SetupOutcome::Configured {
                    account_id: account_id.clone(),
                })
            }

            SetupRequest::Full => match &self.step {
                SetupStep::SignIn => {
                    let sign_in = self.typed_sign_in();
                    if let Err(e) = sign_in.validate() {
                        self.error = Some(e.to_string());
                        return SetupTransition::Continue;
                    }
                    self.step = SetupStep::Verifying;
                    self.error = None;
                    SetupTransition::Verify(sign_in)
                }
                SetupStep::Verifying => SetupTransition::Continue,
                SetupStep::Confirm(verified) => {
                    let choices = AccountChoices {
                        label: self.label.clone(),
                        addresses: parse_email_list(&self.email),
                        history_sync: self.history_sync,
                    };
                    match save_new_account((**verified).clone(), choices) {
                        Ok(account_id) => {
                            SetupTransition::Finished(SetupOutcome::Configured { account_id })
                        }
                        Err(e) => {
                            self.error = Some(e);
                            SetupTransition::Continue
                        }
                    }
                }
            },

            SetupRequest::Edit { account_id, .. } => {
                let jmap_url = self.jmap_url.trim().to_string();
                let username = self.username.trim().to_string();
                let email_addresses = parse_email_list(&self.email);

                let multi = MultiAccountFileConfig::load()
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
                let new_token = (!self.token.is_empty())
                    .then(|| store_token(&username, &jmap_url, &self.token));
                let edited = FileAccountConfig {
                    label,
                    jmap_url,
                    username,
                    email_addresses,
                    history_sync: self.history_sync,
                    ..existing.clone()
                };

                let saved = match new_token {
                    Some(auth) => {
                        let edited = FileAccountConfig { auth, ..edited };
                        keep_or_forget(&edited, |multi| {
                            let before = apply_edit(multi, &edited)?;
                            multi.account_mut(&edited.id)?.auth = edited.auth.clone();
                            Ok((before, multi.accounts.clone()))
                        })
                    }
                    None => MultiAccountFileConfig::update(|multi| {
                        let before = apply_edit(multi, &edited)?;
                        Ok((before, multi.accounts.clone()))
                    }),
                };
                let (before, accounts) = match saved {
                    Ok(saved) => saved,
                    Err(e) => {
                        self.error = Some(e);
                        return SetupTransition::Continue;
                    }
                };
                retire_old_token(&*APP_PASSWORDS, &accounts, &before);
                SetupTransition::Finished(SetupOutcome::Configured {
                    account_id: account_id.clone(),
                })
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

/// Put what the form edits into the account as it is now, leaving what it
/// doesn't (its credential, capabilities, identity) to whoever changed it
/// since the form read it. Returns the account as it was.
fn apply_edit(
    multi: &mut MultiAccountFileConfig,
    edited: &FileAccountConfig,
) -> Result<FileAccountConfig, String> {
    let account = multi.account_mut(&edited.id)?;
    let before = account.clone();
    account.label.clone_from(&edited.label);
    account.jmap_url.clone_from(&edited.jmap_url);
    account.username.clone_from(&edited.username);
    account.email_addresses.clone_from(&edited.email_addresses);
    account.history_sync = edited.history_sync;
    Ok(before)
}

/// After an edit moved a token account to a new server or username (with
/// a new token, stored under the new key), discard the token stored under
/// the old one (#154), unless another account still signs in with it.
/// `accounts` are as saved; `before` is the edited account as it was.
pub(super) fn retire_old_token(
    store: &dyn SecretStore,
    accounts: &[FileAccountConfig],
    before: &FileAccountConfig,
) {
    let key = |a: &FileAccountConfig| match a.auth {
        PasswordBackend::Keyring | PasswordBackend::Plaintext { .. } => {
            Some(password_key(&a.username, &a.jmap_url))
        }
        PasswordBackend::OAuth { .. } => None,
    };
    let Some(old) = key(before) else {
        return;
    };
    if accounts.iter().any(|a| key(a).as_ref() == Some(&old)) {
        return; // Unchanged, or another account's too.
    }
    if let Err(e) = store.discard(&old) {
        log::warn!("Couldn't delete the token the account used before its edit: {e}");
    }
}

/// Store a token: the keyring, else memory for this run, never the config
/// file (`secrets`). The account's backend is `keyring` either way.
pub fn store_token(username: &str, jmap_url: &str, token: &str) -> PasswordBackend {
    store_app_password(username, jmap_url, token);
    PasswordBackend::Keyring
}

#[cfg(test)]
#[path = "submit_tests.rs"]
mod tests;
