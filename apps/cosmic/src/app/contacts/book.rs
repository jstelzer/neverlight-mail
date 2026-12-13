//! The address book dialog (#179): an account's contacts, names and
//! addresses only, filtered as you type (core `contacts::matches`); Write
//! opens compose to one.

use cosmic::app::Task;
use cosmic::widget;
use neverlight_mail_core::contacts::{self, Contact};

use super::ContactsMsg;
use crate::app::{AppModel, Message};

/// The open dialog: whose book, what's typed in its search, its contacts.
#[derive(Debug)]
pub struct BookDialog {
    pub account_id: String,
    pub filter: String,
    pub book: Book,
}

#[derive(Debug)]
pub enum Book {
    Loading,
    Loaded(Vec<Contact>),
}

impl BookDialog {
    /// The contacts matching the search; `None` while loading.
    pub fn shown(&self) -> Option<Vec<&Contact>> {
        match &self.book {
            Book::Loading => None,
            Book::Loaded(list) => Some(
                list.iter()
                    .filter(|c| contacts::matches(c, &self.filter))
                    .collect(),
            ),
        }
    }
}

/// The dialog's search field, focused on opening.
pub fn search_id() -> widget::Id {
    widget::Id::new("contacts-search")
}

impl AppModel {
    pub(super) fn open_book(&mut self, account_id: String) -> Task<Message> {
        let Some(cache) = self.cache.clone() else {
            return Task::none();
        };
        self.contacts_dialog = Some(BookDialog {
            account_id: account_id.clone(),
            filter: String::new(),
            book: Book::Loading,
        });
        let load = cosmic::task::future(async move {
            let list = cache
                .contacts(account_id.clone())
                .await
                .unwrap_or_else(|e| {
                    log::warn!("Reading contacts failed: {e}");
                    Vec::new()
                });
            Message::Contacts(ContactsMsg::BookLoaded(account_id, list))
        });
        Task::batch([load, widget::text_input::focus(search_id())])
    }

    pub(super) fn book_loaded(&mut self, account_id: &str, list: Vec<Contact>) {
        if let Some(book) = &mut self.contacts_dialog
            && book.account_id == account_id
        {
            book.book = Book::Loaded(list);
        }
    }

    /// Close the dialog and open compose from its account, to `contact`.
    pub(super) fn write_to(&mut self, contact: Contact) -> Task<Message> {
        let Some(book) = self.contacts_dialog.take() else {
            return Task::none();
        };
        let opened = self.handle_compose(Message::ComposeNew);
        if !self.compose_phase.is_open() {
            return opened;
        }
        if let Some(idx) = self.account_index(&book.account_id) {
            self.compose_account = idx;
            self.refresh_compose_cache();
        }
        let to = self.update_compose_to(contacts::complete("", &contact));
        Task::batch([opened, to])
    }

    /// The dialog over the main view, while open.
    pub(in crate::app) fn contacts_book_dialog(&self) -> Option<cosmic::Element<'_, Message>> {
        let dialog = self.contacts_dialog.as_ref()?;
        let acct = &self.accounts[self.account_index(&dialog.account_id)?];
        Some(crate::ui::contacts::dialog(&acct.config.label, dialog))
    }
}
