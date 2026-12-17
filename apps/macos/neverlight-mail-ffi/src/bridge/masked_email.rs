//! Masked Email (#177) for Swift: core's `masked_email`. The cache is kept
//! here, as the other apps keep it: replaced whole on each read from the
//! server, and changed with each change the server takes. A failed write is
//! dropped, as `fetch_body`'s is: the next read from the server replaces it.

use super::error::guarded;
use neverlight_mail_core::masked_email::{
    self, MaskedEmail, MaskedEmailAccess, MaskedEmailError, MaskedState, NewMaskedEmail, Purpose,
};

use neverlight_mail_core::policy::{ReadGuard, ReadTicket};
use neverlight_mail_core::store::CacheHandle;

use super::declarations::{FfiMaskedAccess, FfiMaskedEmail, FfiMaskedPurpose, FfiMaskedState};
use super::ffi::FfiError;
use super::types::FfiJmapSession;

/// An account's masked addresses, in the server's order.
pub struct FfiMaskedList {
    list: Vec<MaskedEmail>,
}

impl FfiMaskedList {
    pub(super) fn new(list: Vec<MaskedEmail>) -> Self {
        Self { list }
    }

    pub fn masked_count(&self) -> usize {
        self.list.len()
    }

    pub fn masked_at(&self, index: usize) -> Option<FfiMaskedEmail> {
        self.list.get(index).map(ffi_masked)
    }
}

fn ffi_masked(m: &MaskedEmail) -> FfiMaskedEmail {
    FfiMaskedEmail {
        id: m.id.clone(),
        email: m.email.clone(),
        state: ffi_state(m.state),
        site: m.site().map(str::to_owned),
        description: m.description.clone(),
        typed_site: m.typed_site(),
    }
}

pub(super) fn ffi_purpose(p: &Purpose) -> FfiMaskedPurpose {
    FfiMaskedPurpose {
        site: p.site().map(str::to_owned),
        typed_site: p.typed_site(),
        description: p.description.clone(),
    }
}

fn ffi_state(state: MaskedState) -> FfiMaskedState {
    match state {
        MaskedState::Pending => FfiMaskedState::Pending,
        MaskedState::Enabled => FfiMaskedState::Enabled,
        MaskedState::Disabled => FfiMaskedState::Disabled,
        MaskedState::Deleted => FfiMaskedState::Deleted,
    }
}

fn core_state(state: FfiMaskedState) -> MaskedState {
    match state {
        FfiMaskedState::Pending => MaskedState::Pending,
        FfiMaskedState::Enabled => MaskedState::Enabled,
        FfiMaskedState::Disabled => MaskedState::Disabled,
        FfiMaskedState::Deleted => MaskedState::Deleted,
    }
}

fn ffi_error(e: MaskedEmailError) -> FfiError {
    match e {
        MaskedEmailError::Server(e) => FfiError::from(e),
        refused => FfiError::from(refused.to_string()),
    }
}

pub fn ffi_recipients(to: String, cc: String) -> Vec<String> {
    masked_email::recipients(&to, &cc)
}

impl FfiJmapSession {
    pub fn masked_email_access(&self) -> FfiMaskedAccess {
        match self.masked_access {
            MaskedEmailAccess::Offered => FfiMaskedAccess::Offered,
            MaskedEmailAccess::SignInAgain => FfiMaskedAccess::SignInAgain,
            MaskedEmailAccess::NotOffered => FfiMaskedAccess::NotOffered,
        }
    }

    pub async fn cached_masked_emails(&self) -> Result<FfiMaskedList, FfiError> {
        guarded(async move {
            let Some(cache) = &self.cache else {
                return Ok(FfiMaskedList::new(Vec::new()));
            };
            Ok(FfiMaskedList::new(
                cache.masked_emails(self.account_id.clone()).await?,
            ))
        })
        .await
    }

    pub async fn masked_emails(&self) -> Result<FfiMaskedList, FfiError> {
        guarded(async move {
            if self.masked_access != MaskedEmailAccess::Offered {
                return Ok(FfiMaskedList::new(Vec::new()));
            }
            let read = self.masked_cache.reading().await;
            let list = masked_email::list(&self.client).await?.unwrap_or_default();
            if let Some(cache) = &self.cache {
                self.masked_cache
                    .save_read(cache, &self.account_id, read, list.clone())
                    .await;
            }
            Ok(FfiMaskedList::new(list))
        })
        .await
    }

    pub async fn set_masked_state(
        &self,
        id: String,
        state: FfiMaskedState,
    ) -> Result<FfiMaskedState, FfiError> {
        guarded(async move {
            let state = core_state(state);
            masked_email::set_state(&self.client, &id, state)
                .await
                .map_err(ffi_error)?;
            self.change_cached(|list| {
                if let Some(m) = list.iter_mut().find(|m| m.id == id) {
                    m.state = state;
                }
            })
            .await;
            Ok(ffi_state(state))
        })
        .await
    }

    pub async fn create_masked_email(
        &self,
        site: String,
        note: String,
    ) -> Result<FfiMaskedEmail, FfiError> {
        guarded(async move {
            let new = NewMaskedEmail::for_site(&site, &note).map_err(|e| e.to_string())?;
            let made = masked_email::create(&self.client, &new)
                .await
                .map_err(ffi_error)?;
            let ffi = ffi_masked(&made);
            self.change_cached(|list| list.push(made)).await;
            Ok(ffi)
        })
        .await
    }

    pub async fn edit_masked_email(
        &self,
        id: String,
        site: String,
        note: String,
    ) -> Result<FfiMaskedPurpose, FfiError> {
        guarded(async move {
            let purpose = Purpose::typed(&site, &note).map_err(|e| e.to_string())?;
            masked_email::edit(&self.client, &id, &purpose)
                .await
                .map_err(ffi_error)?;
            self.change_cached(|list| {
                if let Some(m) = list.iter_mut().find(|m| m.id == id) {
                    *m = m.with_purpose(&purpose);
                }
            })
            .await;
            Ok(ffi_purpose(&purpose))
        })
        .await
    }

    /// A change the server took, made to the cached list too.
    async fn change_cached(&self, change: impl FnOnce(&mut Vec<MaskedEmail>)) {
        if let Some(cache) = &self.cache {
            self.masked_cache
                .change(cache, &self.account_id, change)
                .await;
        }
    }
}

/// The account's cached list, kept so a read sent before a change doesn't
/// undo it (#256): core's `ReadGuard`, under one lock that orders each
/// read's save after or before each change, never between its check and
/// its write.
#[derive(Debug, Default)]
pub(crate) struct MaskedCache {
    reads: tokio::sync::Mutex<ReadGuard>,
}

impl MaskedCache {
    /// A read from the server is being sent.
    pub(crate) async fn reading(&self) -> ReadTicket {
        self.reads.lock().await.reading()
    }

    /// The read's list, saved unless a change came since it was sent.
    pub(crate) async fn save_read(
        &self,
        cache: &CacheHandle,
        account_id: &str,
        read: ReadTicket,
        list: Vec<MaskedEmail>,
    ) {
        let reads = self.reads.lock().await;
        if reads.current(read) {
            let _ = cache.save_masked_emails(account_id.to_owned(), list).await;
        }
    }

    /// A change the server took, made to the cached list. Unread, it's
    /// left: the next read from the server replaces it.
    pub(crate) async fn change(
        &self,
        cache: &CacheHandle,
        account_id: &str,
        change: impl FnOnce(&mut Vec<MaskedEmail>),
    ) {
        let mut reads = self.reads.lock().await;
        reads.changed();
        let Ok(mut list) = cache.masked_emails(account_id.to_owned()).await else {
            return;
        };
        change(&mut list);
        let _ = cache.save_masked_emails(account_id.to_owned(), list).await;
    }
}

#[cfg(test)]
#[path = "masked_email_tests.rs"]
mod tests;
