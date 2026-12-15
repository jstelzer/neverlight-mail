//! The full-text index the cache's search reads (#222 step 2): `message_fts`,
//! FTS5 over `messages`, kept in step with it by triggers.
//!
//! - Columns: subject, sender, recipient (To), cc, body_rendered (a body is
//!   indexed once it's been fetched). `messages` has a column of each name,
//!   which an external-content table reads on `rebuild`.
//! - `unicode61 remove_diacritics 2`: "resume" finds "résumé", and the other
//!   way round.
//! - No prefix indexes (`prefix = ...`). Measured at 200,000 messages (a
//!   third with bodies), `prefix = '2 3'` made the cache 57% larger and this
//!   rebuild three times slower (16 s, not 5) to save a few milliseconds on a
//!   two-character prefix, which `search_filter::fts` never asks for; a
//!   three-character one takes about 1 ms either way.

use rusqlite::Transaction;

use super::schema::has_column;

/// `bm25()`'s weight for each column, in the table's order: a word in the
/// subject counts most, then the sender, the recipients, the body.
pub(super) const RANK: &str = "bm25(message_fts, 10.0, 4.0, 2.0, 2.0, 1.0)";

/// The index's tokenizer: "did you mean" folds a typed word with the same
/// one (`search_suggest`).
pub(super) const TOKENIZE: &str = "unicode61 remove_diacritics 2";

const CREATE: &str = "
CREATE VIRTUAL TABLE message_fts USING fts5(
    subject, sender, recipient, cc, body_rendered,
    content = 'messages', content_rowid = 'rowid',
    tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER messages_fts_ai AFTER INSERT ON messages BEGIN
    INSERT INTO message_fts(rowid, subject, sender, recipient, cc, body_rendered)
    VALUES (new.rowid, new.subject, new.sender, new.recipient, new.cc, new.body_rendered);
END;
CREATE TRIGGER messages_fts_ad AFTER DELETE ON messages BEGIN
    INSERT INTO message_fts(message_fts, rowid, subject, sender, recipient, cc, body_rendered)
    VALUES ('delete', old.rowid, old.subject, old.sender, old.recipient, old.cc, old.body_rendered);
END;
CREATE TRIGGER messages_fts_au AFTER UPDATE ON messages BEGIN
    INSERT INTO message_fts(message_fts, rowid, subject, sender, recipient, cc, body_rendered)
    VALUES ('delete', old.rowid, old.subject, old.sender, old.recipient, old.cc, old.body_rendered);
    INSERT INTO message_fts(rowid, subject, sender, recipient, cc, body_rendered)
    VALUES (new.rowid, new.subject, new.sender, new.recipient, new.cc, new.body_rendered);
END;
INSERT INTO message_fts(message_fts) VALUES ('rebuild');
";

/// Step 10: replace the index (subject, sender and body, default tokenizer)
/// with the one above, built from what's cached: once, about 5 s for
/// 200,000 messages, 1 s for 20,000.
pub(super) fn rebuild_index(tx: &Transaction) -> rusqlite::Result<()> {
    if has_column(tx, "main", "message_fts", "recipient")? {
        return Ok(());
    }
    tx.execute_batch(
        "DROP TRIGGER IF EXISTS messages_fts_ai;
         DROP TRIGGER IF EXISTS messages_fts_ad;
         DROP TRIGGER IF EXISTS messages_fts_au;
         DROP TABLE IF EXISTS message_fts;",
    )?;
    tx.execute_batch(CREATE)
}

#[cfg(test)]
#[path = "search_index_tests.rs"]
mod tests;
