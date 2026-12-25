use super::error::guarded;
use neverlight_mail_core::config;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::session::JmapSession;
use neverlight_mail_core::setup::needs_input_after_connect_error;
use neverlight_mail_core::store::{CacheError, CacheHandle};
use neverlight_mail_core::{keyring, mailbox, submit};

use super::ffi;
use super::ffi::FfiError;
use super::types::{FfiAccountList, FfiFolderList, FfiJmapSession};

/// The app's one cache, opened on first use and shared by every session and
/// call, as COSMIC and the TUI share theirs. A handle per account opened the
/// file several times at once at launch (#197). An open that failed is tried
/// again next time.
pub(super) fn shared_cache() -> Result<CacheHandle, CacheError> {
    static CACHE: std::sync::Mutex<Option<CacheHandle>> = std::sync::Mutex::new(None);
    let mut cache = CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(cache) = &*cache {
        return Ok(cache.clone());
    }
    let opened = CacheHandle::open("neverlight-mail")?;
    *cache = Some(opened.clone());
    Ok(opened)
}

pub fn ffi_resolve_accounts() -> Result<FfiAccountList, FfiError> {
    let accounts = config::resolve_all_accounts()?;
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

/// Store a re-entered token: the keyring, else memory for this run, never
/// a file (core's `secrets`). Fails if another copy of the app is changing it.
pub fn ffi_store_token(username: String, jmap_url: String, token: String) -> Result<(), FfiError> {
    Ok(keyring::store_app_password(&username, &jmap_url, &token)?)
}

pub async fn ffi_connect_account(account_id: String) -> Result<FfiJmapSession, FfiError> {
    guarded(async move {
        let accounts = config::resolve_all_accounts()?;

        let account = accounts
            .into_iter()
            .find(|a| a.id == account_id)
            .ok_or_else(|| format!("Account '{}' not found", account_id))?;

        let history_sync = account.history_sync;
        // A rejected credential becomes the same prompt startup uses: sign in
        // again (OAuth) or a new token.
        let (_session, client) = match JmapSession::connect(&account).await {
            Ok(pair) => pair,
            Err(e) => {
                let failure = Failure::from(e);
                return Err(match needs_input_after_connect_error(&account, &failure) {
                    Some(needs) => needs.into(),
                    None => failure.into(),
                });
            }
        };

        // The configured address, else the server's first concrete identity,
        // else who the account signed in as (#128).
        let identities = submit::get_identities(&client).await.unwrap_or_default();
        let signed_in_as = client.signed_in_as();
        let sender = submit::resolve_sender(
            &identities,
            account.email_addresses.first().map(String::as_str),
            &signed_in_as,
        );
        let email_address = sender.map(|(_, from)| from).unwrap_or_default();
        let sender_choices =
            submit::sender_choices(&account.email_addresses, &identities, &signed_in_as);

        let folders = mailbox::fetch_all(&client).await.unwrap_or_default();
        let drafts_mailbox_id = mailbox::find_by_role(&folders, "drafts");

        let masked_access = neverlight_mail_core::masked_email::access(&account.auth, &client);

        // Watch push from now on (core `push::watch`: it listens again by itself
        // and stops only to reconnect or to poll; a wait reports the stop).
        let push = super::push::Push::new(client.clone());
        push.watch();

        Ok(FfiJmapSession {
            client,
            account_id,
            cache: shared_cache().ok(),
            email_address,
            identities,
            sender_choices,
            configured_from: account.email_addresses.clone(),
            drafts_mailbox_id,
            history_sync,
            masked_access,
            push,
            masked_cache: Default::default(),
            rules: Default::default(),
        })
    })
    .await
}

pub async fn ffi_load_cached_folders(account_id: String) -> Result<FfiFolderList, FfiError> {
    guarded(async move {
        let cache = shared_cache().map_err(|e| format!("Cache not available: {e}"))?;
        let folders = cache.load_folders(account_id).await?;
        Ok(FfiFolderList::new(folders))
    })
    .await
}

/// Threads per page of a mailbox's list (first page and each "load more").
pub fn ffi_thread_page_size() -> u32 {
    neverlight_mail_core::threads::THREAD_PAGE_SIZE
}
