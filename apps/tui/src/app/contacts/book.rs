//! `C`: the active account's address book (#179), names and addresses
//! only. Typing filters it (core `contacts::matches`), ↑↓ pick, Enter
//! opens compose to the picked contact, Esc closes.

use crossterm::event::KeyCode;
use neverlight_mail_core::contacts::{self, Contact};

use super::ContactsResult;
use crate::app::{App, AppEvent, BgResult};
use crate::compose::ComposeMode;

/// The panel's keys, shown in its title.
pub const BOOK_KEYS: &str = "type to search · ↑↓ · Enter write · Esc close";

pub struct ContactsPanel {
    pub account_idx: usize,
    pub filter: String,
    pub book: Book,
    /// Which of the matching contacts is picked.
    pub selected: usize,
}

pub enum Book {
    Loading,
    Loaded(Vec<Contact>),
}

impl ContactsPanel {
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

impl App {
    /// `C`: the active account's contacts, where its server offers them.
    pub(in crate::app) fn open_contacts(&mut self) {
        let account_idx = self.active_account;
        let Some(acct) = self.accounts.get(account_idx) else {
            return;
        };
        let offered = acct.client.as_ref().is_some_and(contacts::offered);
        if !offered {
            self.status = "This account's server, or its sign-in, doesn't offer contacts".into();
            return;
        }
        self.contacts_panel = Some(ContactsPanel {
            account_idx,
            filter: String::new(),
            book: Book::Loading,
            selected: 0,
        });
        let account_id = acct.config.id.clone();
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let list = cache.contacts(account_id).await.unwrap_or_else(|e| {
                log::warn!("Reading contacts failed: {e}");
                Vec::new()
            });
            let _ = tx.send(BgResult::Contacts(ContactsResult::Book {
                account_idx,
                list,
            }));
        });
    }

    pub(super) fn book_loaded(&mut self, account_idx: usize, list: Vec<Contact>) {
        if let Some(panel) = &mut self.contacts_panel
            && panel.account_idx == account_idx
        {
            panel.book = Book::Loaded(list);
        }
    }

    pub(in crate::app) fn handle_contacts_key(&mut self, code: KeyCode) -> AppEvent {
        let Some(panel) = self.contacts_panel.as_mut() else {
            return AppEvent::Continue;
        };
        let shown = panel.shown().map_or(0, |s| s.len());
        match code {
            KeyCode::Esc => self.contacts_panel = None,
            KeyCode::Down => panel.selected = (panel.selected + 1).min(shown.saturating_sub(1)),
            KeyCode::Up => panel.selected = panel.selected.saturating_sub(1),
            KeyCode::Backspace => {
                panel.filter.pop();
                panel.selected = 0;
            }
            KeyCode::Char(c) => {
                panel.filter.push(c);
                panel.selected = 0;
            }
            KeyCode::Enter => {
                let picked = panel
                    .shown()
                    .and_then(|s| s.get(panel.selected).map(|c| (*c).clone()));
                if let Some(contact) = picked {
                    self.contacts_panel = None;
                    self.write_to(&contact);
                }
            }
            _ => {}
        }
        AppEvent::Continue
    }

    /// Compose from the active account, to `contact`.
    fn write_to(&mut self, contact: &Contact) {
        self.start_compose(ComposeMode::New);
        let Some(state) = self.compose.as_mut() else {
            return;
        };
        state.to = contacts::complete("", contact);
        state.active_field = crate::compose::ComposeField::Subject;
        self.draft_edited();
    }
}
