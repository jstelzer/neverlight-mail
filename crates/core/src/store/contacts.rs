//! Each account's contacts (#179): every address of every card, with the
//! card's name, for recipient suggestions; and each address book account's
//! `ContactCard/changes` state. Nothing else of a card is kept.
//!
//! The search keys are the name and address lowercased in Rust (Unicode),
//! so a prefix matches whatever its case; SQLite's own `lower()` folds ASCII
//! only.

use rusqlite::{Connection, OptionalExtension, Row, params};
use tokio::sync::oneshot;

use super::commands::CacheCmd;
use super::error::{CacheError, sqlite};
use super::handle::CacheHandle;
use super::state_base::{Current, Saved, check_book};
use crate::engine::contacts::{BookChanges, Contact, Replace};

const SAVE: &str = "Failed to save contacts";
const READ: &str = "Failed to read contacts";

type Reply<T> = oneshot::Sender<Result<T, CacheError>>;

/// The schema step (`schema::STEPS`).
pub(super) fn create_tables(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    if super::schema::has_table(tx, "main", "contact_books")? {
        return Ok(());
    }
    tx.execute_batch(
        "CREATE TABLE contact_books (
            account_id TEXT NOT NULL,
            book       TEXT NOT NULL,
            state      TEXT NOT NULL,
            PRIMARY KEY (account_id, book)
        );
        CREATE TABLE contact_addresses (
            account_id TEXT NOT NULL,
            book       TEXT NOT NULL,
            card_id    TEXT NOT NULL,
            position   INTEGER NOT NULL,
            name       TEXT NOT NULL,
            email      TEXT NOT NULL,
            name_key   TEXT NOT NULL,
            email_key  TEXT NOT NULL,
            PRIMARY KEY (account_id, book, card_id, position)
        );
        CREATE INDEX contact_addresses_email ON contact_addresses (account_id, email_key);
        CREATE INDEX contact_addresses_name ON contact_addresses (account_id, name_key);",
    )
}

pub(super) enum ContactCmd {
    State(String, String, Reply<Option<String>>),
    Save(String, String, BookChanges, Reply<Saved>),
    KeepBooks(String, Vec<String>, Reply<()>),
    Suggest(String, String, usize, Reply<Vec<Contact>>),
    List(String, Reply<Vec<Contact>>),
}

impl CacheHandle {
    /// The `/changes` state last saved for address book account `book`;
    /// `None` before its first sync.
    pub(crate) async fn contact_book_state(
        &self,
        account_id: String,
        book: String,
    ) -> Result<Option<String>, CacheError> {
        self.ask(|reply| CacheCmd::Contact(ContactCmd::State(account_id, book, reply)))
            .await
    }

    /// Save a book's changes and its new state, together, only if the
    /// book's state is still the changes' base (#295); `Stale` writes
    /// nothing.
    pub(crate) async fn save_contact_book(
        &self,
        account_id: String,
        book: String,
        changes: BookChanges,
    ) -> Result<Saved, CacheError> {
        self.ask(|reply| CacheCmd::Contact(ContactCmd::Save(account_id, book, changes, reply)))
            .await
    }

    /// Forget every book of `account_id` but `books`.
    pub(crate) async fn keep_contact_books(
        &self,
        account_id: String,
        books: Vec<String>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::Contact(ContactCmd::KeepBooks(account_id, books, reply)))
            .await
    }

    /// Up to `limit` contacts for what's typed in a recipient field: an
    /// address starting with it, or a name with a word starting with it,
    /// case aside. Named ones first, by name; one per address. Blank
    /// suggests nothing.
    pub async fn suggest_contacts(
        &self,
        account_id: String,
        typed: String,
        limit: usize,
    ) -> Result<Vec<Contact>, CacheError> {
        self.ask(|reply| CacheCmd::Contact(ContactCmd::Suggest(account_id, typed, limit, reply)))
            .await
    }

    /// Every contact of `account_id`, in the order suggestions come: named
    /// ones first, by name; one per address. For browsing the address book.
    pub async fn contacts(&self, account_id: String) -> Result<Vec<Contact>, CacheError> {
        self.ask(|reply| CacheCmd::Contact(ContactCmd::List(account_id, reply)))
            .await
    }
}

pub(super) fn run(conn: &Connection, cmd: ContactCmd) {
    match cmd {
        ContactCmd::State(account_id, book, reply) => {
            let _ = reply.send(do_state(conn, &account_id, &book));
        }
        ContactCmd::Save(account_id, book, changes, reply) => {
            let _ = reply.send(do_save(conn, &account_id, &book, &changes));
        }
        ContactCmd::KeepBooks(account_id, books, reply) => {
            let _ = reply.send(do_keep_books(conn, &account_id, &books));
        }
        ContactCmd::Suggest(account_id, typed, limit, reply) => {
            let _ = reply.send(do_suggest(conn, &account_id, &typed, limit));
        }
        ContactCmd::List(account_id, reply) => {
            let _ = reply.send(do_list(conn, &account_id));
        }
    }
}

pub(super) fn do_state(
    conn: &Connection,
    account_id: &str,
    book: &str,
) -> Result<Option<String>, CacheError> {
    conn.query_row(
        "SELECT state FROM contact_books WHERE account_id = ?1 AND book = ?2",
        [account_id, book],
        |row| row.get("state"),
    )
    .optional()
    .map_err(sqlite(READ))
}

pub(super) fn do_save(
    conn: &Connection,
    account_id: &str,
    book: &str,
    changes: &BookChanges,
) -> Result<Saved, CacheError> {
    let tx = conn.unchecked_transaction().map_err(sqlite(SAVE))?;
    let Some(current) = check_book(&tx, account_id, book, &changes.base)? else {
        return Ok(Saved::Stale);
    };
    write_book(&current, account_id, book, changes)?;
    tx.commit().map_err(sqlite(SAVE))?;
    Ok(Saved::Written)
}

/// A book's changes and state, in the checked transaction.
fn write_book(
    current: &Current<'_>,
    account_id: &str,
    book: &str,
    changes: &BookChanges,
) -> Result<(), CacheError> {
    let tx = current.tx();
    if changes.replace == Replace::All {
        tx.execute(
            "DELETE FROM contact_addresses WHERE account_id = ?1 AND book = ?2",
            [account_id, book],
        )
        .map_err(sqlite(SAVE))?;
    }
    let forget = |card: &str| {
        tx.execute(
            "DELETE FROM contact_addresses
             WHERE account_id = ?1 AND book = ?2 AND card_id = ?3",
            [account_id, book, card],
        )
        .map_err(sqlite(SAVE))
    };
    for card in &changes.destroyed {
        forget(card)?;
    }
    for card in &changes.upsert {
        forget(&card.id)?;
        for (position, email) in card.emails.iter().enumerate() {
            tx.execute(
                "INSERT INTO contact_addresses
                     (account_id, book, card_id, position, name, email, name_key, email_key)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    account_id,
                    book,
                    card.id,
                    position as i64,
                    card.name,
                    email,
                    card.name.to_lowercase(),
                    email.to_lowercase(),
                ],
            )
            .map_err(sqlite(SAVE))?;
        }
    }
    tx.execute(
        "INSERT INTO contact_books (account_id, book, state) VALUES (?1, ?2, ?3)
         ON CONFLICT (account_id, book) DO UPDATE SET state = excluded.state",
        params![account_id, book, changes.state],
    )
    .map_err(sqlite(SAVE))?;
    Ok(())
}

pub(super) fn do_keep_books(
    conn: &Connection,
    account_id: &str,
    books: &[String],
) -> Result<(), CacheError> {
    let tx = conn.unchecked_transaction().map_err(sqlite(SAVE))?;
    let cached: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT book FROM contact_books WHERE account_id = ?1")
            .map_err(sqlite(READ))?;
        let rows = stmt
            .query_map([account_id], |row| row.get("book"))
            .map_err(sqlite(READ))?;
        rows.collect::<Result<_, _>>().map_err(sqlite(READ))?
    };
    for gone in cached.iter().filter(|b| !books.contains(b)) {
        for table in ["contact_addresses", "contact_books"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE account_id = ?1 AND book = ?2"),
                [account_id, gone.as_str()],
            )
            .map_err(sqlite(SAVE))?;
        }
    }
    tx.commit().map_err(sqlite(SAVE))
}

pub(super) fn do_suggest(
    conn: &Connection,
    account_id: &str,
    typed: &str,
    limit: usize,
) -> Result<Vec<Contact>, CacheError> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let escaped = typed
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let starts = format!("{escaped}%");
    let word = format!("% {escaped}%");
    let mut stmt = conn
        .prepare(&format!(
            "SELECT name, email FROM contact_addresses
             WHERE account_id = ?1
               AND (email_key LIKE ?2 ESCAPE '\\'
                    OR name_key LIKE ?2 ESCAPE '\\'
                    OR name_key LIKE ?3 ESCAPE '\\')
             ORDER BY {ORDER}",
        ))
        .map_err(sqlite(READ))?;
    let rows = stmt
        .query_map(params![account_id, starts, word], row)
        .map_err(sqlite(READ))?;
    once_each(rows, limit)
}

pub(super) fn do_list(conn: &Connection, account_id: &str) -> Result<Vec<Contact>, CacheError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT name, email FROM contact_addresses WHERE account_id = ?1 ORDER BY {ORDER}"
        ))
        .map_err(sqlite(READ))?;
    let rows = stmt.query_map([account_id], row).map_err(sqlite(READ))?;
    once_each(rows, usize::MAX)
}

/// Named first, by name; a card's addresses in its order.
const ORDER: &str = "name_key = '', name_key, position, email_key";

/// Up to `limit` contacts from `rows`, the first of each address (case
/// aside): an address in two cards, or two books, shows once.
fn once_each(
    rows: impl Iterator<Item = rusqlite::Result<Contact>>,
    limit: usize,
) -> Result<Vec<Contact>, CacheError> {
    let mut found: Vec<Contact> = Vec::new();
    for contact in rows {
        let contact = contact.map_err(sqlite(READ))?;
        if found
            .iter()
            .any(|c| c.email.eq_ignore_ascii_case(&contact.email))
        {
            continue;
        }
        found.push(contact);
        if found.len() == limit {
            break;
        }
    }
    Ok(found)
}

fn row(row: &Row) -> rusqlite::Result<Contact> {
    Ok(Contact {
        name: row.get("name")?,
        email: row.get("email")?,
    })
}

#[cfg(test)]
#[path = "contacts_tests.rs"]
mod tests;
