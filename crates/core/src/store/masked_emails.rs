//! Each account's masked addresses (#177), cached so a message shows the
//! site it came for without waiting on the server. The list is fetched
//! whole (Masked Email has no `/changes`), so a save replaces it.

use jiff::Timestamp;
use rusqlite::{Connection, Row, params};
use tokio::sync::oneshot;

use super::commands::CacheCmd;
use super::error::{CacheError, sqlite};
use super::handle::CacheHandle;
use crate::engine::masked_email::{MaskedEmail, MaskedState};

const SAVE: &str = "Failed to save masked addresses";
const READ: &str = "Failed to read masked addresses";

type Reply<T> = oneshot::Sender<Result<T, CacheError>>;

/// The schema step (`schema::STEPS`).
pub(super) fn create_table(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    if super::schema::has_table(tx, "main", "masked_emails")? {
        return Ok(());
    }
    tx.execute_batch(
        "CREATE TABLE masked_emails (
            account_id      TEXT NOT NULL,
            id              TEXT NOT NULL,
            email           TEXT NOT NULL,
            state           TEXT NOT NULL,
            for_domain      TEXT,
            description     TEXT NOT NULL,
            created_by      TEXT NOT NULL,
            created_at      TEXT,
            last_message_at TEXT,
            PRIMARY KEY (account_id, id)
        );",
    )
}

pub(super) enum MaskedEmailCmd {
    Save(String, Vec<MaskedEmail>, Reply<()>),
    Load(String, Reply<Vec<MaskedEmail>>),
}

impl CacheHandle {
    /// Replace `account_id`'s masked addresses with `list`.
    pub async fn save_masked_emails(
        &self,
        account_id: String,
        list: Vec<MaskedEmail>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::MaskedEmail(MaskedEmailCmd::Save(account_id, list, reply)))
            .await
    }

    /// `account_id`'s masked addresses as last saved.
    pub async fn masked_emails(&self, account_id: String) -> Result<Vec<MaskedEmail>, CacheError> {
        self.ask(|reply| CacheCmd::MaskedEmail(MaskedEmailCmd::Load(account_id, reply)))
            .await
    }
}

pub(super) fn run(conn: &Connection, cmd: MaskedEmailCmd) {
    match cmd {
        MaskedEmailCmd::Save(account_id, list, reply) => {
            let _ = reply.send(do_save(conn, &account_id, &list));
        }
        MaskedEmailCmd::Load(account_id, reply) => {
            let _ = reply.send(do_load(conn, &account_id));
        }
    }
}

pub(super) fn do_save(
    conn: &Connection,
    account_id: &str,
    list: &[MaskedEmail],
) -> Result<(), CacheError> {
    let tx = conn.unchecked_transaction().map_err(sqlite(SAVE))?;
    tx.execute(
        "DELETE FROM masked_emails WHERE account_id = ?1",
        [account_id],
    )
    .map_err(sqlite(SAVE))?;
    for m in list {
        tx.execute(
            "INSERT INTO masked_emails (account_id, id, email, state, for_domain, description,
                 created_by, created_at, last_message_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                account_id,
                m.id,
                m.email,
                m.state.as_str(),
                m.for_domain,
                m.description,
                m.created_by,
                m.created_at.map(|t| t.to_string()),
                m.last_message_at.map(|t| t.to_string()),
            ],
        )
        .map_err(sqlite(SAVE))?;
    }
    tx.commit().map_err(sqlite(SAVE))
}

pub(super) fn do_load(conn: &Connection, account_id: &str) -> Result<Vec<MaskedEmail>, CacheError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, email, state, for_domain, description, created_by, created_at,
                    last_message_at
             FROM masked_emails WHERE account_id = ?1 ORDER BY email",
        )
        .map_err(sqlite(READ))?;
    let rows = stmt.query_map([account_id], row).map_err(sqlite(READ))?;
    rows.collect::<Result<_, _>>().map_err(sqlite(READ))
}

fn row(row: &Row) -> rusqlite::Result<MaskedEmail> {
    let date = |name: &str| -> rusqlite::Result<Option<Timestamp>> {
        let text: Option<String> = row.get(name)?;
        Ok(text.and_then(|t| t.parse().ok()))
    };
    let state: String = row.get("state")?;
    Ok(MaskedEmail {
        id: row.get("id")?,
        email: row.get("email")?,
        // Only `as_str` writes it; an unknown one reads as enabled.
        state: MaskedState::parse(&state).unwrap_or(MaskedState::Enabled),
        for_domain: row.get("for_domain")?,
        description: row.get("description")?,
        created_by: row.get("created_by")?,
        created_at: date("created_at")?,
        last_message_at: date("last_message_at")?,
    })
}

#[cfg(test)]
#[path = "masked_emails_tests.rs"]
mod tests;
