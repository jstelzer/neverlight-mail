use neverlight_mail_core::config::{self, AuthMethod, ConfigNeedsInput};
use neverlight_mail_core::session::JmapSession;
use neverlight_mail_core::setup::{
    is_oauth_reauth_error, SetupInput, SetupModel, SetupOutcome, SetupTransition,
};
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::{keyring, mailbox, submit};

use super::ffi;
use super::types::{FfiAccountList, FfiFolderList, FfiJmapSession};

fn format_config_error(e: ConfigNeedsInput) -> String {
    match e {
        ConfigNeedsInput::FullSetup => "SETUP_NEEDED".to_string(),
        ConfigNeedsInput::TokenOnly {
            account_id,
            username,
            jmap_url,
            ..
        } => format!("TOKEN_NEEDED:{}:{}:{}", account_id, username, jmap_url),
        ConfigNeedsInput::OAuthReauth {
            account_id,
            username,
            jmap_url,
            ..
        } => {
            // Look up OAuth metadata from config file for re-auth
            let (issuer, client_id, resource, token_endpoint) =
                lookup_oauth_metadata(&account_id).unwrap_or_default();
            format!(
                "OAUTH_REAUTH:{}:{}:{}:{}:{}:{}:{}",
                account_id, username, jmap_url, issuer, client_id, resource, token_endpoint,
            )
        }
    }
}

fn lookup_oauth_metadata(account_id: &str) -> Option<(String, String, String, String)> {
    let multi = config::MultiAccountFileConfig::load().ok()??;
    let fac = multi.accounts.iter().find(|a| a.id == account_id)?;
    match &fac.auth {
        config::AuthBackend::OAuth {
            issuer,
            client_id,
            resource,
            token_endpoint,
            ..
        } => Some((
            issuer.clone(),
            client_id.clone(),
            resource.clone(),
            token_endpoint.clone(),
        )),
        _ => None,
    }
}

pub fn ffi_resolve_accounts() -> Result<FfiAccountList, String> {
    let accounts = config::resolve_all_accounts().map_err(format_config_error)?;
    Ok(FfiAccountList::new(
        accounts
            .into_iter()
            .map(|a| ffi::FfiAccountInfo {
                id: a.id,
                label: a.label,
                jmap_url: a.jmap_url,
                username: a.username,
                email: a.email_addresses.first().cloned().unwrap_or_default(),
            })
            .collect(),
    ))
}

pub fn ffi_store_token(username: String, jmap_url: String, token: String) -> Result<(), String> {
    keyring::set_password(&username, &jmap_url, &token)
}

pub fn ffi_setup_submit(
    jmap_url: String,
    username: String,
    token: String,
    email: String,
    label: String,
) -> Result<(), String> {
    use neverlight_mail_core::setup::FieldId;

    let needs = ConfigNeedsInput::FullSetup;
    let mut model = SetupModel::from_config_needs(&needs);

    model.update(SetupInput::SetField(FieldId::JmapUrl, jmap_url));
    model.update(SetupInput::SetField(FieldId::Username, username));
    model.update(SetupInput::SetField(FieldId::Token, token));
    model.update(SetupInput::SetField(FieldId::Email, email));
    model.update(SetupInput::SetField(FieldId::Label, label));

    if let Some(err) = model.validate() {
        return Err(err);
    }

    match model.update(SetupInput::Submit) {
        SetupTransition::Finished(SetupOutcome::Configured) => Ok(()),
        SetupTransition::Finished(SetupOutcome::Cancelled) => Err("Setup cancelled".to_string()),
        SetupTransition::Continue => Err(model.error.unwrap_or_else(|| "Setup failed".to_string())),
    }
}

pub async fn ffi_connect_account(account_id: String) -> Result<FfiJmapSession, String> {
    let accounts = config::resolve_all_accounts().map_err(format_config_error)?;

    let account = accounts
        .into_iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| format!("Account '{}' not found", account_id))?;

    let history_sync = account.history_sync;
    let (_session, client) = match JmapSession::connect(&account).await {
        Ok(pair) => pair,
        Err(e) if is_oauth_reauth_error(&e) => {
            if let AuthMethod::OAuth {
                issuer,
                client_id,
                resource,
                token_endpoint,
                ..
            } = &account.auth
            {
                return Err(format!(
                    "OAUTH_REAUTH:{}:{}:{}:{}:{}:{}:{}",
                    account.id,
                    account.username,
                    account.jmap_url,
                    issuer,
                    client_id,
                    resource,
                    token_endpoint,
                ));
            }
            return Err(e);
        }
        Err(e) => return Err(e),
    };

    // The configured address, else the server's first concrete identity.
    let identities = submit::get_identities(&client).await.unwrap_or_default();
    let sender = submit::resolve_sender(
        &identities,
        account.email_addresses.first().map(String::as_str),
    );
    let email_address = sender.map(|(_, from)| from).unwrap_or_default();
    let sender_choices = submit::sender_choices(&account.email_addresses, &identities);

    let folders = mailbox::fetch_all(&client).await.unwrap_or_default();
    let drafts_mailbox_id = mailbox::find_by_role(&folders, "drafts");
    let sent_mailbox_id = mailbox::find_by_role(&folders, "sent");

    let (push_tx, push_rx) = tokio::sync::mpsc::channel::<String>(16);

    // Spawn persistent SSE listener. It reconnects on error with backoff.
    // If the server doesn't support push, the task exits and wait_for_changes
    // returns an error, which makes Swift fall back to polling.
    {
        let push_client = client.clone();
        tokio::spawn(async move {
            use neverlight_mail_core::push;
            let config = push::EventSourceConfig {
                close_after: 0, // persistent — never auto-close
                ping: 60,
                ..Default::default()
            };
            let mut backoff_secs = 1u64;
            loop {
                let tx = push_tx.clone();
                let result = push::listen(&push_client, &config, move |change| {
                    let types: Vec<String> = change.changed.keys().cloned().collect();
                    let _ = tx.try_send(types.join(","));
                })
                .await;

                // If the receiver is dropped (session gone), stop.
                if push_tx.is_closed() {
                    break;
                }

                match result {
                    Ok(()) => {
                        // Stream ended cleanly (server closed). Reconnect immediately.
                        backoff_secs = 1;
                    }
                    Err(e) => {
                        eprintln!("SSE listener error, reconnecting in {backoff_secs}s: {e}");
                        tokio::time::sleep(std::time::Duration::from_secs(backoff_secs)).await;
                        backoff_secs = (backoff_secs * 2).min(60);
                    }
                }
            }
        });
    }

    Ok(FfiJmapSession {
        client,
        account_id,
        cache: CacheHandle::open("neverlight-mail").ok(),
        email_address,
        identities,
        sender_choices,
        drafts_mailbox_id,
        sent_mailbox_id,
        history_sync,
        push_rx: tokio::sync::Mutex::new(push_rx),
    })
}

pub async fn ffi_load_cached_folders(account_id: String) -> Result<FfiFolderList, String> {
    let cache =
        CacheHandle::open("neverlight-mail").map_err(|e| format!("Cache not available: {e}"))?;
    let folders = cache.load_folders(account_id).await?;
    Ok(FfiFolderList::new(folders))
}

/// Threads per page of a mailbox's list (first page and each "load more").
pub fn ffi_thread_page_size() -> u32 {
    neverlight_mail_core::threads::THREAD_PAGE_SIZE
}
