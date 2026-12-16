//! Masked Email (#177) for Swift: core's `masked_email`. The cache is kept
//! here, as the other apps keep it: replaced whole on each read from the
//! server, and changed with each change the server takes. A failed write is
//! dropped, as `fetch_body`'s is: the next read from the server replaces it.

use neverlight_mail_core::masked_email::{
    self, MaskedEmail, MaskedEmailAccess, MaskedEmailError, MaskedState, NewMaskedEmail, Purpose,
};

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
        let Some(cache) = &self.cache else {
            return Ok(FfiMaskedList::new(Vec::new()));
        };
        Ok(FfiMaskedList::new(
            cache.masked_emails(self.account_id.clone()).await?,
        ))
    }

    pub async fn masked_emails(&self) -> Result<FfiMaskedList, FfiError> {
        if self.masked_access != MaskedEmailAccess::Offered {
            return Ok(FfiMaskedList::new(Vec::new()));
        }
        let list = masked_email::list(&self.client).await?.unwrap_or_default();
        self.save_list(list.clone()).await;
        Ok(FfiMaskedList::new(list))
    }

    pub async fn set_masked_state(
        &self,
        id: String,
        state: FfiMaskedState,
    ) -> Result<FfiMaskedState, FfiError> {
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
    }

    pub async fn create_masked_email(
        &self,
        site: String,
        note: String,
    ) -> Result<FfiMaskedEmail, FfiError> {
        let new = NewMaskedEmail::for_site(&site, &note).map_err(|e| e.to_string())?;
        let made = masked_email::create(&self.client, &new)
            .await
            .map_err(ffi_error)?;
        let ffi = ffi_masked(&made);
        self.change_cached(|list| list.push(made)).await;
        Ok(ffi)
    }

    pub async fn edit_masked_email(
        &self,
        id: String,
        site: String,
        note: String,
    ) -> Result<FfiMaskedPurpose, FfiError> {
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
    }

    /// A change the server took, made to the cached list too. Unread, it's
    /// left: the next read from the server replaces it.
    async fn change_cached(&self, change: impl FnOnce(&mut Vec<MaskedEmail>)) {
        let Some(cache) = &self.cache else {
            return;
        };
        let Ok(mut list) = cache.masked_emails(self.account_id.clone()).await else {
            return;
        };
        change(&mut list);
        self.save_list(list).await;
    }

    async fn save_list(&self, list: Vec<MaskedEmail>) {
        if let Some(cache) = &self.cache {
            let _ = cache
                .save_masked_emails(self.account_id.clone(), list)
                .await;
        }
    }
}

#[cfg(test)]
#[path = "masked_email_tests.rs"]
mod tests;
