//! Contacts (#179) for Swift: core's `contacts` and the cache's lookups.

use super::error::guarded;
use neverlight_mail_core::contacts::{self, Contact, ContactsSync};

use super::declarations::{FfiContact, FfiContactsSync};
use super::ffi::FfiError;
use super::types::FfiJmapSession;

/// How many suggestions a field shows.
const SHOWN: usize = 6;

/// Contacts, in the cache's order.
pub struct FfiContactList {
    list: Vec<Contact>,
}

impl FfiContactList {
    pub(super) fn new(list: Vec<Contact>) -> Self {
        Self { list }
    }

    pub fn contact_count(&self) -> usize {
        self.list.len()
    }

    pub fn contact_at(&self, index: usize) -> Option<FfiContact> {
        self.list.get(index).map(|c| FfiContact {
            name: c.name.clone(),
            email: c.email.clone(),
        })
    }
}

fn core_contact(c: FfiContact) -> Contact {
    Contact {
        name: c.name,
        email: c.email,
    }
}

pub fn ffi_contact_typing(field: String) -> String {
    contacts::typing(&field).to_owned()
}

pub fn ffi_contact_complete(field: String, contact: FfiContact) -> String {
    contacts::complete(&field, &core_contact(contact))
}

pub fn ffi_contact_recipient(contact: FfiContact) -> String {
    core_contact(contact).recipient()
}

pub fn ffi_contact_matches(contact: FfiContact, typed: String) -> bool {
    contacts::matches(&core_contact(contact), &typed)
}

impl FfiJmapSession {
    pub fn contacts_offered(&self) -> bool {
        contacts::offered(&self.client)
    }

    pub async fn sync_contacts(&self) -> Result<FfiContactsSync, FfiError> {
        guarded(async move {
            let Some(cache) = &self.cache else {
                return Ok(FfiContactsSync::NotOffered);
            };
            Ok(
                match contacts::sync(&self.client, cache, &self.account_id).await? {
                    ContactsSync::NotOffered => FfiContactsSync::NotOffered,
                    ContactsSync::Synced { .. } => FfiContactsSync::Synced,
                },
            )
        })
        .await
    }

    pub async fn suggest_contacts(&self, typed: String) -> Result<FfiContactList, FfiError> {
        guarded(async move {
            let Some(cache) = &self.cache else {
                return Ok(FfiContactList::new(Vec::new()));
            };
            Ok(FfiContactList::new(
                cache
                    .suggest_contacts(self.account_id.clone(), typed, SHOWN)
                    .await?,
            ))
        })
        .await
    }

    pub async fn contacts(&self) -> Result<FfiContactList, FfiError> {
        guarded(async move {
            let Some(cache) = &self.cache else {
                return Ok(FfiContactList::new(Vec::new()));
            };
            Ok(FfiContactList::new(
                cache.contacts(self.account_id.clone()).await?,
            ))
        })
        .await
    }
}

#[cfg(test)]
#[path = "contacts_tests.rs"]
mod tests;
