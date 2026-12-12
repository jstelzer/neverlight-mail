use neverlight_mail_core::config::{self, ConfigNeedsInput};
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::session::JmapSession;
use neverlight_mail_core::setup::{
    SetupInput, SetupModel, SetupOutcome, SetupTransition, needs_input_after_connect_error,
};
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::{keyring, mailbox, submit};

use super::ffi;
use super::ffi::FfiError;
use super::types::{FfiAccountList, FfiFolderList, FfiJmapSession};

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

pub fn ffi_store_token(username: String, jmap_url: String, token: String) -> Result<(), FfiError> {
    Ok(keyring::set_password(&username, &jmap_url, &token)?)
}

pub fn ffi_setup_submit(
    jmap_url: String,
    username: String,
    token: String,
    email: String,
    label: String,
) -> Result<(), FfiError> {
    use neverlight_mail_core::setup::FieldId;

    let needs = ConfigNeedsInput::FullSetup;
    let mut model = SetupModel::from_config_needs(&needs);

    model.update(SetupInput::SetField(FieldId::JmapUrl, jmap_url));
    model.update(SetupInput::SetField(FieldId::Username, username));
    model.update(SetupInput::SetField(FieldId::Token, token));
    model.update(SetupInput::SetField(FieldId::Email, email));
    model.update(SetupInput::SetField(FieldId::Label, label));

    if let Some(err) = model.validate() {
        return Err(err.into());
    }

    match model.update(SetupInput::Submit) {
        SetupTransition::Finished(SetupOutcome::Configured) => Ok(()),
        SetupTransition::Finished(SetupOutcome::Cancelled) => Err("Setup cancelled".into()),
        SetupTransition::Continue => Err(model
            .error
            .unwrap_or_else(|| "Setup failed".to_string())
            .into()),
    }
}

pub async fn ffi_connect_account(account_id: String) -> Result<FfiJmapSession, FfiError> {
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

    // Watch push (core `push::watch`: it listens again by itself and stops
    // only to reconnect or to poll; wait_for_changes reports the stop).
    let push_rx = super::push::spawn_watch(client.clone());

    Ok(FfiJmapSession {
        client,
        account_id,
        cache: CacheHandle::open("neverlight-mail").ok(),
        email_address,
        identities,
        sender_choices,
        drafts_mailbox_id,
        history_sync,
        push_rx: tokio::sync::Mutex::new(Some(push_rx)),
    })
}

pub async fn ffi_load_cached_folders(account_id: String) -> Result<FfiFolderList, FfiError> {
    let cache =
        CacheHandle::open("neverlight-mail").map_err(|e| format!("Cache not available: {e}"))?;
    let folders = cache.load_folders(account_id).await?;
    Ok(FfiFolderList::new(folders))
}

/// Threads per page of a mailbox's list (first page and each "load more").
pub fn ffi_thread_page_size() -> u32 {
    neverlight_mail_core::threads::THREAD_PAGE_SIZE
}
