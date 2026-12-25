//! The cache schema, the drafts schema, and their migrations (#15).
//!
//! In each database, `PRAGMA user_version` is the number of its steps
//! ([`STEPS`] for the cache, [`DRAFT_STEPS`] for drafts) already applied.
//! `migrate.rs` applies them.

use rusqlite::{Connection, Transaction};

use super::error::{CacheError, sqlite};
use super::migrate::{run, use_wal};

/// One migration: a name for errors and logs, and the change.
pub(super) type Step = (&'static str, fn(&Transaction) -> rusqlite::Result<()>);

/// Every migration, oldest first. Only ever append: a step's position is its
/// version. Each step must be idempotent (#197): run again, it finds its work
/// done and changes nothing (`every_step_can_run_twice`). A step commits
/// whole, so checking for the first thing it makes is enough. To re-render
/// cached bodies after `html-safe-md` changes its output, append a step that
/// calls [`invalidate_bodies`].
pub(super) const STEPS: &[Step] = &[
    ("baseline", baseline),
    ("drop messages.thread_depth", drop_thread_depth),
    ("messages.cc", add_messages_cc),
    // html-safe-md renders with htmd instead of html2md (#27).
    ("re-render bodies: htmd", invalidate_bodies),
    ("folders.rights", add_folders_rights),
    ("drop messages.mailbox_id", drop_messages_mailbox_id),
    ("mailbox_threads", super::thread_index::add_thread_index),
    ("masked_emails", super::masked_emails::create_table),
    ("contacts", super::contacts::create_tables),
    (
        "message_fts: to, cc, diacritics",
        super::search_index::rebuild_index,
    ),
    // render_email_plain skips a stub plain part for the HTML (#233).
    (
        "re-render stub bodies",
        super::body_queries::drop_stub_bodies,
    ),
    // is_junk_plain also skips a plain part that's its HTML's stylesheet
    // (#285): the same step finds those now.
    (
        "re-render stylesheet bodies",
        super::body_queries::drop_stub_bodies,
    ),
    // html-safe-md drops elements hidden with display: none or `hidden`
    // (#288), so a cached body can show text the sender hid (a mobile copy,
    // a preheader), and search indexes it. Only the render is cached, so
    // which bodies had any can't be told: every one is rendered again.
    ("re-render bodies: hidden elements", invalidate_bodies),
    ("removed_accounts", super::accounts::mark_in_cache),
    ("pending_sort", super::pending_sort::create_table),
];

/// The drafts database's migrations (#10), attached as `drafts`. Same rule:
/// only ever append.
const DRAFT_STEPS: &[Step] = &[
    ("drafts", create_drafts),
    ("draft.attachments_at", add_attachments_at),
    ("draft.responds_to", add_responds_to),
    ("draft.send_state", add_send_state),
    ("sent_from", super::sent_from::create_table),
    ("draft.canceled_seen", add_canceled_seen),
    ("draft_copy", super::draft_copies::create_table),
    ("draft.bcc_addrs", add_bcc),
    ("removed_accounts", super::accounts::mark_in_drafts),
];

/// Bring the cache to the current schema.
pub(super) fn migrate(conn: &mut Connection) -> Result<(), CacheError> {
    run(conn, "main", STEPS)
}

/// Attach the drafts database at `path` (`:memory:` for a throwaway one) as
/// `drafts`, and bring it to the current schema. Unlike the cache, it's never
/// moved aside: a failure here is the caller's to report.
pub(super) fn attach_drafts(conn: &mut Connection, path: &str) -> Result<(), CacheError> {
    conn.execute("ATTACH DATABASE ?1 AS drafts", [path])
        .map_err(sqlite("Failed to open the drafts database"))?;
    if path != ":memory:" {
        use_wal(conn, "drafts")?;
    }
    run(conn, "drafts", DRAFT_STEPS)
}

/// The tables as they were before the cache had versions.
const BASELINE: &str = "
CREATE TABLE IF NOT EXISTS folders (
    account_id TEXT NOT NULL,
    path TEXT NOT NULL,
    name TEXT NOT NULL,
    mailbox_id TEXT NOT NULL,
    role TEXT,
    sort_order INTEGER DEFAULT 0,
    unread_count INTEGER DEFAULT 0,
    total_count INTEGER DEFAULT 0,
    PRIMARY KEY (account_id, path),
    UNIQUE (account_id, mailbox_id)
);

CREATE TABLE IF NOT EXISTS messages (
    account_id TEXT NOT NULL,
    email_id TEXT NOT NULL,
    mailbox_id TEXT NOT NULL,
    subject TEXT,
    sender TEXT,
    date TEXT,
    timestamp INTEGER NOT NULL DEFAULT 0,
    is_read INTEGER DEFAULT 0,
    is_starred INTEGER DEFAULT 0,
    has_attachments INTEGER DEFAULT 0,
    thread_id TEXT,
    body_rendered TEXT,
    flags_server INTEGER DEFAULT 0,
    flags_local INTEGER DEFAULT 0,
    pending_op TEXT,
    message_id TEXT,
    in_reply_to TEXT,
    thread_depth INTEGER DEFAULT 0,
    body_markdown TEXT,
    reply_to TEXT,
    recipient TEXT,
    PRIMARY KEY (account_id, email_id),
    FOREIGN KEY (account_id, mailbox_id) REFERENCES folders(account_id, mailbox_id)
);

CREATE INDEX IF NOT EXISTS idx_messages_mailbox
    ON messages(account_id, mailbox_id, timestamp DESC);

CREATE TABLE IF NOT EXISTS attachments (
    account_id TEXT NOT NULL,
    email_id TEXT NOT NULL,
    idx INTEGER NOT NULL,
    filename TEXT NOT NULL DEFAULT 'unnamed',
    mime_type TEXT NOT NULL DEFAULT 'application/octet-stream',
    data BLOB NOT NULL,
    PRIMARY KEY (account_id, email_id, idx),
    FOREIGN KEY (account_id, email_id) REFERENCES messages(account_id, email_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS sync_state (
    account_id TEXT NOT NULL,
    resource TEXT NOT NULL,
    state TEXT NOT NULL,
    PRIMARY KEY (account_id, resource)
);

CREATE INDEX IF NOT EXISTS idx_messages_message_id ON messages(message_id);
CREATE INDEX IF NOT EXISTS idx_folders_account ON folders(account_id);
CREATE INDEX IF NOT EXISTS idx_messages_account_mailbox
    ON messages(account_id, mailbox_id, timestamp DESC);
CREATE INDEX IF NOT EXISTS idx_messages_thread ON messages(account_id, thread_id);

CREATE VIRTUAL TABLE IF NOT EXISTS message_fts USING fts5(
    subject, sender, body_rendered, content='messages', content_rowid='rowid'
);
CREATE TRIGGER IF NOT EXISTS messages_fts_ai AFTER INSERT ON messages BEGIN
    INSERT INTO message_fts(rowid, subject, sender, body_rendered)
    VALUES (new.rowid, new.subject, new.sender, new.body_rendered);
END;
CREATE TRIGGER IF NOT EXISTS messages_fts_ad AFTER DELETE ON messages BEGIN
    INSERT INTO message_fts(message_fts, rowid, subject, sender, body_rendered)
    VALUES ('delete', old.rowid, old.subject, old.sender, old.body_rendered);
END;
CREATE TRIGGER IF NOT EXISTS messages_fts_au AFTER UPDATE ON messages BEGIN
    INSERT INTO message_fts(message_fts, rowid, subject, sender, body_rendered)
    VALUES ('delete', old.rowid, old.subject, old.sender, old.body_rendered);
    INSERT INTO message_fts(rowid, subject, sender, body_rendered)
    VALUES (new.rowid, new.subject, new.sender, new.body_rendered);
END;

CREATE TABLE IF NOT EXISTS mailbox_coverage (
    account_id         TEXT NOT NULL,
    mailbox_id         TEXT NOT NULL,
    oldest_email_id    TEXT,
    oldest_received_at INTEGER,
    reached_end        INTEGER NOT NULL,
    PRIMARY KEY (account_id, mailbox_id)
);

DROP TABLE IF EXISTS backfill_progress;
";

/// Step 1: a fresh database gets the whole pre-versioning schema; one from
/// before versions gets whatever its one-shot migrations hadn't done yet,
/// read from their marker tables. The markers are then dropped.
fn baseline(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(BASELINE)?;

    if !has_table(tx, "main", "_fts_rebuild_v1")? {
        tx.execute_batch("INSERT INTO message_fts(message_fts) VALUES ('rebuild')")?;
    }
    // Bodies cached before render v5 are re-rendered.
    if !has_table(tx, "main", "_body_cache_v5")? {
        invalidate_bodies(tx)?;
    }
    // Email/changes state is account-global (RFC 8620 §5.2), not per mailbox.
    tx.execute("DELETE FROM sync_state WHERE resource LIKE 'Email:%'", [])?;

    // A message can be in several mailboxes; messages.mailbox_id was the first.
    if !has_table(tx, "main", "message_mailboxes")? {
        tx.execute_batch(
            "CREATE TABLE message_mailboxes (
                account_id TEXT NOT NULL,
                email_id TEXT NOT NULL,
                mailbox_id TEXT NOT NULL,
                PRIMARY KEY (account_id, email_id, mailbox_id),
                FOREIGN KEY (account_id, email_id)
                    REFERENCES messages(account_id, email_id) ON DELETE CASCADE
            );
            CREATE INDEX idx_msg_mbox_lookup ON message_mailboxes(account_id, mailbox_id);
            INSERT INTO message_mailboxes (account_id, email_id, mailbox_id)
                SELECT account_id, email_id, mailbox_id FROM messages
                WHERE mailbox_id IS NOT NULL;",
        )?;
    }
    // When a pending op was set, so a stuck one expires.
    if !has_column(tx, "main", "messages", "pending_op_at")? {
        tx.execute_batch(
            "ALTER TABLE messages ADD COLUMN pending_op_at INTEGER;
             UPDATE messages SET pending_op_at = strftime('%s', 'now')
                 WHERE pending_op IS NOT NULL;",
        )?;
    }
    // Each folder's parent. Dropping the Mailbox state makes the next sync
    // fetch every mailbox and fill it in.
    if !has_column(tx, "main", "folders", "parent_id")? {
        tx.execute_batch(
            "ALTER TABLE folders ADD COLUMN parent_id TEXT;
             DELETE FROM sync_state WHERE resource = 'Mailbox';",
        )?;
    }

    let markers: Vec<String> = tx
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND (
                 name LIKE '\\_body\\_cache\\_v%' ESCAPE '\\'
                 OR name IN ('_fts_rebuild_v1', '_email_state_v2',
                             '_pending_op_at_v1', '_folder_parent_id_v1'))",
        )?
        .query_map([], |row| row.get("name"))?
        .collect::<rusqlite::Result<_>>()?;
    for marker in markers {
        tx.execute_batch(&format!("DROP TABLE \"{marker}\""))?;
    }
    Ok(())
}

/// Step 2: conversations are flat; nothing reads or writes `thread_depth`.
fn drop_thread_depth(tx: &Transaction) -> rusqlite::Result<()> {
    if !has_column(tx, "main", "messages", "thread_depth")? {
        return Ok(());
    }
    tx.execute_batch("ALTER TABLE messages DROP COLUMN thread_depth")
}

/// Step 3: a message's Cc list, for reply-all (#39). Rows cached before it
/// have none until the server sends them again (any sync or conversation
/// load that includes them), as `recipient` held only the first To.
fn add_messages_cc(tx: &Transaction) -> rusqlite::Result<()> {
    if has_column(tx, "main", "messages", "cc")? {
        return Ok(());
    }
    tx.execute_batch("ALTER TABLE messages ADD COLUMN cc TEXT")
}

/// Step 5: a mailbox's `myRights` as `MailboxRights` bits (#103). NULL, for
/// folders cached before it, allows all until the next folder sync.
fn add_folders_rights(tx: &Transaction) -> rusqlite::Result<()> {
    if has_column(tx, "main", "folders", "rights")? {
        return Ok(());
    }
    tx.execute_batch("ALTER TABLE folders ADD COLUMN rights INTEGER")
}

/// Step 6: drop the legacy `messages.mailbox_id` (#21). Membership is
/// `message_mailboxes`; the column was written but never read, and its
/// foreign key to `folders` refused an email whose first mailbox wasn't
/// cached, or the removal of a folder an email named there but had left.
///
/// The column has an index and a foreign key, so `DROP COLUMN` can't remove
/// it: the table is rebuilt, the way SQLite documents (`run` turns foreign
/// keys off, so dropping the old table doesn't cascade to attachments and
/// membership). Rowids are kept, so the full-text index still matches.
fn drop_messages_mailbox_id(tx: &Transaction) -> rusqlite::Result<()> {
    const COLUMNS: &str = "rowid, account_id, email_id, subject, sender, date, timestamp, \
        is_read, is_starred, has_attachments, thread_id, body_rendered, flags_server, \
        flags_local, pending_op, message_id, in_reply_to, body_markdown, reply_to, \
        recipient, pending_op_at, cc";
    tx.execute_batch(&format!(
        "CREATE TABLE messages_new (
            account_id TEXT NOT NULL,
            email_id TEXT NOT NULL,
            subject TEXT,
            sender TEXT,
            date TEXT,
            timestamp INTEGER NOT NULL DEFAULT 0,
            is_read INTEGER DEFAULT 0,
            is_starred INTEGER DEFAULT 0,
            has_attachments INTEGER DEFAULT 0,
            thread_id TEXT,
            body_rendered TEXT,
            flags_server INTEGER DEFAULT 0,
            flags_local INTEGER DEFAULT 0,
            pending_op TEXT,
            message_id TEXT,
            in_reply_to TEXT,
            body_markdown TEXT,
            reply_to TEXT,
            recipient TEXT,
            pending_op_at INTEGER,
            cc TEXT,
            PRIMARY KEY (account_id, email_id)
        );
        INSERT INTO messages_new ({COLUMNS}) SELECT {COLUMNS} FROM messages;
        DROP TABLE messages;
        ALTER TABLE messages_new RENAME TO messages;
        CREATE INDEX idx_messages_message_id ON messages(message_id);
        CREATE INDEX idx_messages_thread ON messages(account_id, thread_id);
        CREATE TRIGGER messages_fts_ai AFTER INSERT ON messages BEGIN
            INSERT INTO message_fts(rowid, subject, sender, body_rendered)
            VALUES (new.rowid, new.subject, new.sender, new.body_rendered);
        END;
        CREATE TRIGGER messages_fts_ad AFTER DELETE ON messages BEGIN
            INSERT INTO message_fts(message_fts, rowid, subject, sender, body_rendered)
            VALUES ('delete', old.rowid, old.subject, old.sender, old.body_rendered);
        END;
        CREATE TRIGGER messages_fts_au AFTER UPDATE ON messages BEGIN
            INSERT INTO message_fts(message_fts, rowid, subject, sender, body_rendered)
            VALUES ('delete', old.rowid, old.subject, old.sender, old.body_rendered);
            INSERT INTO message_fts(rowid, subject, sender, body_rendered)
            VALUES (new.rowid, new.subject, new.sender, new.body_rendered);
        END;"
    ))
}

/// Drafts step 1. `to_addrs`/`cc_addrs` hold recipients as typed.
/// `server_email_id` is the server copy; it's current when `synced_at` is
/// at least `updated_at` (both milliseconds since the epoch).
fn create_drafts(tx: &Transaction) -> rusqlite::Result<()> {
    if has_table(tx, "drafts", "draft")? {
        return Ok(());
    }
    tx.execute_batch(
        "CREATE TABLE drafts.draft (
            draft_id        TEXT PRIMARY KEY,
            account_id      TEXT NOT NULL,
            from_addr       TEXT NOT NULL,
            to_addrs        TEXT NOT NULL,
            cc_addrs        TEXT NOT NULL,
            subject         TEXT NOT NULL,
            body            TEXT NOT NULL,
            in_reply_to     TEXT,
            reference_ids   TEXT,
            server_email_id TEXT,
            updated_at      INTEGER NOT NULL,
            synced_at       INTEGER
        );
        CREATE INDEX drafts.idx_draft_account ON draft(account_id, updated_at DESC);
        CREATE TABLE drafts.draft_attachment (
            draft_id  TEXT NOT NULL REFERENCES draft(draft_id) ON DELETE CASCADE,
            idx       INTEGER NOT NULL,
            filename  TEXT NOT NULL,
            mime_type TEXT NOT NULL,
            data      BLOB NOT NULL,
            blob_id   TEXT,
            PRIMARY KEY (draft_id, idx)
        );",
    )
}

/// Drafts step 2: when the attachments were last replaced (ms), so a push
/// that uploaded them records blob IDs only for the attachments it uploaded.
fn add_attachments_at(tx: &Transaction) -> rusqlite::Result<()> {
    if has_column(tx, "drafts", "draft", "attachments_at")? {
        return Ok(());
    }
    tx.execute_batch(
        "ALTER TABLE drafts.draft ADD COLUMN attachments_at INTEGER NOT NULL DEFAULT 0",
    )
}

/// Drafts step 3 (#102): the message a draft replies to or forwards.
/// `responds_how` is `reply` or `forward`; both are NULL for a new message.
fn add_responds_to(tx: &Transaction) -> rusqlite::Result<()> {
    if has_column(tx, "drafts", "draft", "responds_to")? {
        return Ok(());
    }
    tx.execute_batch(
        "ALTER TABLE drafts.draft ADD COLUMN responds_to TEXT;
         ALTER TABLE drafts.draft ADD COLUMN responds_how TEXT;",
    )
}

/// Drafts step 4: the outbox (#11). A draft with a `send_state` is queued
/// (`queued`: due at `send_next_at`), being sent (`sending`: claimed at
/// `send_claimed_at` by one process), or `failed` (`send_error`). NULL is a
/// draft. `send_attempts` counts failed attempts; times are milliseconds
/// since the epoch.
fn add_send_state(tx: &Transaction) -> rusqlite::Result<()> {
    if has_column(tx, "drafts", "draft", "send_state")? {
        return Ok(());
    }
    tx.execute_batch(
        "ALTER TABLE drafts.draft ADD COLUMN send_state TEXT;
         ALTER TABLE drafts.draft ADD COLUMN queued_at INTEGER;
         ALTER TABLE drafts.draft ADD COLUMN send_attempts INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE drafts.draft ADD COLUMN send_next_at INTEGER;
         ALTER TABLE drafts.draft ADD COLUMN send_claimed_at INTEGER;
         ALTER TABLE drafts.draft ADD COLUMN send_error TEXT;",
    )
}

/// Drafts step 6 (#240): the submissions found canceled in another app
/// that the outbox has reported (a JSON array of IDs). A retry sends the
/// message despite them; a new cancellation is reported again.
fn add_canceled_seen(tx: &Transaction) -> rusqlite::Result<()> {
    if has_column(tx, "drafts", "draft", "canceled_seen")? {
        return Ok(());
    }
    tx.execute_batch("ALTER TABLE drafts.draft ADD COLUMN canceled_seen TEXT;")
}

/// Drafts step 8 (#350): Bcc, as typed, like `to_addrs` and `cc_addrs`.
fn add_bcc(tx: &Transaction) -> rusqlite::Result<()> {
    if has_column(tx, "drafts", "draft", "bcc_addrs")? {
        return Ok(());
    }
    tx.execute_batch("ALTER TABLE drafts.draft ADD COLUMN bcc_addrs TEXT NOT NULL DEFAULT '';")
}

/// Drop cached bodies so the next view fetches and renders them again.
fn invalidate_bodies(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE messages SET body_rendered = NULL, body_markdown = NULL
             WHERE body_rendered IS NOT NULL OR body_markdown IS NOT NULL",
        [],
    )?;
    Ok(())
}

/// Whether database `db` (`main` or `drafts`) has the table.
pub(super) fn has_table(tx: &Transaction, db: &str, name: &str) -> rusqlite::Result<bool> {
    tx.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM \"{db}\".sqlite_master \
             WHERE type = 'table' AND name = ?1) AS found"
        ),
        [name],
        |row| row.get("found"),
    )
}

/// Whether table `table` in database `db` has the column.
pub(super) fn has_column(
    tx: &Transaction,
    db: &str,
    table: &str,
    column: &str,
) -> rusqlite::Result<bool> {
    tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1, ?2) WHERE name = ?3) AS found",
        [table, db, column],
        |row| row.get("found"),
    )
}

/// An in-memory cache at the current schema, for tests.
#[cfg(test)]
pub(super) fn migrated_in_memory() -> Connection {
    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    conn.execute_batch("PRAGMA foreign_keys = ON;")
        .expect("foreign keys");
    migrate(&mut conn).expect("migrate");
    attach_drafts(&mut conn, ":memory:").expect("attach drafts");
    conn
}

#[cfg(test)]
#[path = "schema_tests.rs"]
mod tests;
