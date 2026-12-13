//! The addresses an account has sent from (#152), in the attached `drafts`
//! database: a preference the user builds up, so it lives with the drafts,
//! which are never rebuilt, not with the cache, which may be.
//!
//! A new message starts on the most recent one, and the From menu lists
//! them first (`submit::ordered_senders`). One row per address (any case),
//! with when it was last sent from.

use rusqlite::{Connection, params};
use tokio::sync::oneshot;

use super::commands::CacheCmd;
use super::drafts::now_ms;
use super::error::{CacheError, sqlite};
use super::handle::CacheHandle;

type Reply<T> = oneshot::Sender<Result<T, CacheError>>;

/// The schema step (`schema::DRAFT_STEPS`).
pub(super) fn create_table(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    if super::schema::has_table(tx, "drafts", "sent_from")? {
        return Ok(());
    }
    tx.execute_batch(
        "CREATE TABLE drafts.sent_from (
            account_id TEXT NOT NULL,
            address    TEXT NOT NULL COLLATE NOCASE,
            last_used  INTEGER NOT NULL,
            PRIMARY KEY (account_id, address)
        );",
    )
}

pub(super) enum SentFromCmd {
    Record(String, String, i64, Reply<()>),
    List(String, Reply<Vec<String>>),
}

impl CacheHandle {
    /// Note that `account_id` just sent from `address`.
    pub async fn record_sent_from(
        &self,
        account_id: String,
        address: String,
    ) -> Result<(), CacheError> {
        let now = now_ms();
        self.ask(|reply| CacheCmd::SentFrom(SentFromCmd::Record(account_id, address, now, reply)))
            .await
    }

    /// The addresses `account_id` has sent from, most recent first.
    pub async fn sent_from(&self, account_id: String) -> Result<Vec<String>, CacheError> {
        self.ask(|reply| CacheCmd::SentFrom(SentFromCmd::List(account_id, reply)))
            .await
    }
}

pub(super) fn run(conn: &Connection, cmd: SentFromCmd) {
    match cmd {
        SentFromCmd::Record(account_id, address, at, reply) => {
            let _ = reply.send(do_record(conn, &account_id, &address, at));
        }
        SentFromCmd::List(account_id, reply) => {
            let _ = reply.send(do_list(conn, &account_id));
        }
    }
}

/// `at` only moves forward for an address, so two sends in one millisecond
/// keep their order by the later write.
pub(super) fn do_record(
    conn: &Connection,
    account_id: &str,
    address: &str,
    at: i64,
) -> Result<(), CacheError> {
    let address = address.trim();
    if address.is_empty() {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO drafts.sent_from (account_id, address, last_used) VALUES (?1, ?2, ?3)
         ON CONFLICT (account_id, address) DO UPDATE SET
             address = excluded.address,
             last_used = max(excluded.last_used, last_used + 1)",
        params![account_id, address, at],
    )
    .map_err(sqlite("Failed to record the From address"))?;
    Ok(())
}

pub(super) fn do_list(conn: &Connection, account_id: &str) -> Result<Vec<String>, CacheError> {
    let mut stmt = conn
        .prepare(
            "SELECT address FROM drafts.sent_from WHERE account_id = ?1
             ORDER BY last_used DESC",
        )
        .map_err(sqlite("Failed to read From addresses"))?;
    let rows = stmt
        .query_map([account_id], |row| row.get("address"))
        .map_err(sqlite("Failed to read From addresses"))?;
    rows.collect::<Result<_, _>>()
        .map_err(sqlite("Failed to read From addresses"))
}

#[cfg(test)]
#[path = "sent_from_tests.rs"]
mod tests;
