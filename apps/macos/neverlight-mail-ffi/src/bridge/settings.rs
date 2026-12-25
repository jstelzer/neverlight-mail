//! Account settings: read and edit accounts as the config file has them, so
//! the settings screen works for an account that can't connect.

use super::error::guarded;
use neverlight_mail_core::config::{self, AuthBackend, FileAccountConfig, HistorySync};
use neverlight_mail_core::setup::{
    FieldId, SetupFields, SetupInput, SetupModel, SetupOutcome, SetupTransition, SignsIn,
};

use super::declarations::FfiRemoval;
use super::ffi::FfiError;
use super::ffi::{FfiAccountSettings, FfiAuthKind, FfiHistorySyncMode, FfiOAuthReauthInfo};

pub struct FfiAccountSettingsList {
    items: Vec<FileAccountConfig>,
}

impl FfiAccountSettingsList {
    pub fn settings_count(&self) -> usize {
        self.items.len()
    }

    pub fn settings_at(&self, index: usize) -> Option<FfiAccountSettings> {
        self.items.get(index).map(to_ffi)
    }
}

fn to_ffi(account: &FileAccountConfig) -> FfiAccountSettings {
    let (history_sync, max_per_mailbox) = match account.history_sync {
        HistorySync::Off => (FfiHistorySyncMode::Off, None),
        HistorySync::On { max_per_mailbox } => (FfiHistorySyncMode::On, max_per_mailbox),
    };
    FfiAccountSettings {
        id: account.id.clone(),
        label: account.label.clone(),
        jmap_url: account.jmap_url.clone(),
        username: account.username.clone(),
        email_addresses: account.email_addresses.join(", "),
        auth: match account.auth {
            AuthBackend::OAuth { .. } => FfiAuthKind::OAuth,
            AuthBackend::Keyring | AuthBackend::Plaintext { .. } => FfiAuthKind::Token,
        },
        history_sync,
        max_per_mailbox,
    }
}

fn history_sync(settings: &FfiAccountSettings) -> HistorySync {
    match settings.history_sync {
        FfiHistorySyncMode::Off => HistorySync::Off,
        FfiHistorySyncMode::On => HistorySync::On {
            max_per_mailbox: settings.max_per_mailbox,
        },
    }
}

/// Every configured account, in config order. Empty without a config file.
pub fn ffi_account_settings() -> Result<FfiAccountSettingsList, FfiError> {
    let items = config::MultiAccountFileConfig::load()?
        .map(|multi| multi.accounts)
        .unwrap_or_default();
    Ok(FfiAccountSettingsList { items })
}

/// Save an edited account through the setup model's Edit flow, which
/// validates it. An empty `token` keeps the stored credential; changing the
/// server or username requires one.
pub fn ffi_save_account_settings(
    settings: FfiAccountSettings,
    token: String,
) -> Result<(), FfiError> {
    let mut model = SetupModel::for_edit(
        settings.id.clone(),
        SetupFields {
            label: settings.label.clone(),
            jmap_url: settings.jmap_url.clone(),
            username: settings.username.clone(),
            email: settings.email_addresses.clone(),
            history_sync: history_sync(&settings),
            signs_in: match settings.auth {
                FfiAuthKind::OAuth => SignsIn::Browser,
                FfiAuthKind::Token => SignsIn::Token,
            },
        },
    );
    model.update(SetupInput::SetField(FieldId::Token, token));
    match model.update(SetupInput::Submit) {
        SetupTransition::Finished(SetupOutcome::Configured { .. }) => Ok(()),
        SetupTransition::Finished(SetupOutcome::Cancelled) => Err("Edit cancelled".into()),
        // An edit saves in one step; it never signs in (only a new account does).
        SetupTransition::Continue
        | SetupTransition::Verify(_)
        | SetupTransition::VerifyReauth { .. } => {
            Err(model.error.unwrap_or_else(|| "Save failed".into()).into())
        }
    }
}

/// What re-authorizing an OAuth account needs, from its config entry.
/// Typed, so URLs (which contain ':') never go through a delimited string.
pub fn ffi_oauth_reauth_info(account_id: String) -> Result<FfiOAuthReauthInfo, FfiError> {
    let multi = config::MultiAccountFileConfig::load()?.ok_or("No config file")?;
    let account = multi
        .accounts
        .into_iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| format!("Account '{account_id}' not found"))?;
    let AuthBackend::OAuth {
        issuer,
        client_id,
        resource,
        token_endpoint,
        ..
    } = account.auth
    else {
        return Err("This account signs in with a token, not OAuth".into());
    };
    Ok(FfiOAuthReauthInfo {
        account_id: account.id,
        username: account.username,
        jmap_url: account.jmap_url,
        issuer,
        client_id,
        resource,
        token_endpoint,
    })
}

/// Remove an account: its config entry, stored credential, and cached mail.
/// Once the entry is gone the account is removed, whatever happens to the
/// rest: that's an answer, not an error, so Swift always drops it.
pub async fn ffi_remove_account(account_id: String) -> Result<FfiRemoval, FfiError> {
    guarded(async move {
        if let Err(e) = config::remove_account(&account_id)
            && is_configured(&account_id)
        {
            return Err(e.into());
        }
        super::removed::mark(&account_id);
        let cleaned = match super::connect::shared_cache() {
            Ok(cache) => config::clean_removed(&cache, &account_id).await,
            Err(e) => Err(format!("Cache not available: {e}")),
        };
        Ok(match cleaned {
            Ok(()) => FfiRemoval::Done,
            Err(_logged) => FfiRemoval::CleanupPending,
        })
    })
    .await
}

/// Whether the account is still in the config file; yes, if that can't be
/// read. Another app may have removed it already.
fn is_configured(account_id: &str) -> bool {
    match config::MultiAccountFileConfig::load() {
        Ok(Some(multi)) => multi.accounts.iter().any(|a| a.id == account_id),
        Ok(None) => false,
        Err(_) => true,
    }
}

/// Clean what earlier removals couldn't.
pub async fn ffi_finish_removals() -> Result<FfiRemoval, FfiError> {
    guarded(async move {
        let cache =
            super::connect::shared_cache().map_err(|e| format!("Cache not available: {e}"))?;
        Ok(match config::finish_removals(&cache).await {
            0 => FfiRemoval::Done,
            _ => FfiRemoval::CleanupPending,
        })
    })
    .await
}

/// Boundary test (#33).
pub fn ffi_fixture_echo_removal(value: FfiRemoval) -> FfiRemoval {
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(history_sync: HistorySync) -> FileAccountConfig {
        FileAccountConfig {
            id: "a".into(),
            label: "Mail".into(),
            jmap_url: "https://mail.example/jmap/session".into(),
            username: "me".into(),
            auth: AuthBackend::Keyring,
            email_addresses: vec!["me@example.com".into(), "*@example.org".into()],
            capabilities: Default::default(),
            history_sync,
            server_identity: None,
        }
    }

    #[test]
    fn history_sync_round_trips_through_the_ffi_shape() {
        for setting in [
            HistorySync::Off,
            HistorySync::On {
                max_per_mailbox: None,
            },
            HistorySync::On {
                max_per_mailbox: Some(500),
            },
        ] {
            let ffi = to_ffi(&account(setting));
            assert_eq!(history_sync(&ffi), setting);
        }
    }

    #[test]
    fn addresses_are_joined_for_editing() {
        let ffi = to_ffi(&account(HistorySync::Off));
        assert_eq!(ffi.email_addresses, "me@example.com, *@example.org");
        assert!(matches!(ffi.auth, FfiAuthKind::Token));
    }
}
