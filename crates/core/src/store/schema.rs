use rusqlite::Connection;

/// Schema DDL run on open.
///
/// JMAP-native schema: uses TEXT IDs (email_id, mailbox_id, thread_id)
/// instead of INTEGER hashes.
pub(super) const SCHEMA: &str = "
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
    thread_depth INTEGER DEFAULT 0, -- unused (conversations are flat); kept to avoid a table rebuild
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
";

/// Sync state table — added in Phase 3.
/// Stores JMAP state tokens per (account, resource) for delta sync.
const SYNC_STATE_DDL: &str = "
CREATE TABLE IF NOT EXISTS sync_state (
    account_id TEXT NOT NULL,
    resource TEXT NOT NULL,
    state TEXT NOT NULL,
    PRIMARY KEY (account_id, resource)
);
";

/// Run forward-only migrations.
pub(super) fn run_migrations(conn: &Connection) {
    // Sync state table
    if let Err(e) = conn.execute_batch(SYNC_STATE_DDL) {
        log::warn!("sync_state migration failed: {}", e);
    }
    // Index on message_id for threading lookups
    let indexes = [
        "CREATE INDEX IF NOT EXISTS idx_messages_message_id ON messages(message_id)",
        "CREATE INDEX IF NOT EXISTS idx_folders_account ON folders(account_id)",
        "CREATE INDEX IF NOT EXISTS idx_messages_account_mailbox ON messages(account_id, mailbox_id, timestamp DESC)",
        "CREATE INDEX IF NOT EXISTS idx_messages_thread ON messages(account_id, thread_id)",
    ];
    for sql in &indexes {
        if let Err(e) = conn.execute(sql, []) {
            log::warn!("Index creation failed: {}", e);
        }
    }

    // FTS5 full-text search index
    let fts_ddl = [
        "CREATE VIRTUAL TABLE IF NOT EXISTS message_fts USING fts5(
            subject,
            sender,
            body_rendered,
            content='messages',
            content_rowid='rowid'
        )",
        "CREATE TRIGGER IF NOT EXISTS messages_fts_ai AFTER INSERT ON messages BEGIN
          INSERT INTO message_fts(rowid, subject, sender, body_rendered)
          VALUES (new.rowid, new.subject, new.sender, new.body_rendered);
        END",
        "CREATE TRIGGER IF NOT EXISTS messages_fts_ad AFTER DELETE ON messages BEGIN
          INSERT INTO message_fts(message_fts, rowid, subject, sender, body_rendered)
          VALUES('delete', old.rowid, old.subject, old.sender, old.body_rendered);
        END",
        "CREATE TRIGGER IF NOT EXISTS messages_fts_au AFTER UPDATE ON messages BEGIN
          INSERT INTO message_fts(message_fts, rowid, subject, sender, body_rendered)
          VALUES('delete', old.rowid, old.subject, old.sender, old.body_rendered);
          INSERT INTO message_fts(rowid, subject, sender, body_rendered)
          VALUES (new.rowid, new.subject, new.sender, new.body_rendered);
        END",
    ];
    for ddl in &fts_ddl {
        if let Err(e) = conn.execute_batch(ddl) {
            log::warn!(
                "FTS5 migration failed ({}): {}",
                ddl.chars().take(60).collect::<String>(),
                e
            );
        }
    }

    // One-shot FTS rebuild after initial trigger creation.
    // Subsequent startups skip this — the triggers keep the index in sync.
    migrate_fts_rebuild(conn);

    // Invalidate cached rendered bodies so they re-render through the updated
    // html-safe-md pipeline. Once per BODY_RENDER_VERSION.
    migrate_invalidate_body_cache(conn);

    // Migrate Email state from per-mailbox to account-global.
    // Old keys like "Email:mb1" are stale — delete them so the next sync
    // falls through to a full resync with the correct "Email" key.
    migrate_email_state_to_global(conn);

    // Multi-mailbox junction table: a message can be in multiple mailboxes.
    migrate_message_mailboxes(conn);

    // Backfill positions are replaced by mailbox coverage.
    drop_backfill_progress(conn);

    // Pending-op expiry timestamp column.
    migrate_pending_op_at(conn);

    // Per-mailbox cache coverage for thread-list paging.
    migrate_mailbox_coverage(conn);

    // Folder hierarchy: each folder's parent mailbox.
    migrate_folder_parent_id(conn);
}

/// One-shot FTS5 index rebuild. Runs once after triggers are created to
/// populate the index from existing messages. Subsequent startups skip this
/// since the insert/update/delete triggers keep the index in sync.
fn migrate_fts_rebuild(conn: &Connection) {
    let already_done: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='_fts_rebuild_v1')",
            [],
            |row| row.get(0),
        )
        .unwrap_or(false);

    if already_done {
        return;
    }

    log::info!("Rebuilding FTS5 index from existing content (one-time)");
    if let Err(e) = conn.execute_batch(
        "INSERT INTO message_fts(message_fts) VALUES('rebuild');
         CREATE TABLE IF NOT EXISTS _fts_rebuild_v1 (migrated INTEGER DEFAULT 1);
         INSERT INTO _fts_rebuild_v1 VALUES (1);",
    ) {
        log::warn!("FTS5 rebuild migration failed: {}", e);
    }
}

/// Version of the body rendering (html-safe-md) whose output is cached.
/// Bump it when the converter's output changes: cached bodies from older
/// versions are dropped once, and re-fetched and re-rendered on next view.
///
/// - v2: layout tables, leaked CSS and tracking URLs stripped.
/// - v3: table rows on one line, long bare URLs shown as their host.
/// - v4: hard-wrapped plain text rejoined into paragraphs.
/// - v5: links with long URLs keep their targets.
const BODY_RENDER_VERSION: u32 = 5;

/// One-shot per `BODY_RENDER_VERSION`: NULL out cached body columns so the
/// cache-first path misses and the body is rendered again. A marker table
/// records the version done; with no cached bodies, only the marker is set.
fn migrate_invalidate_body_cache(conn: &Connection) {
    let marker = format!("_body_cache_v{BODY_RENDER_VERSION}");
    let already_done: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
            [&marker],
            |row| row.get(0),
        )
        .unwrap_or(false);
    if already_done {
        return;
    }

    log::info!("Invalidating cached email bodies for re-rendering (render v{BODY_RENDER_VERSION})");
    if let Err(e) = conn.execute_batch(&format!(
        "UPDATE messages SET body_rendered = NULL, body_markdown = NULL
             WHERE body_rendered IS NOT NULL OR body_markdown IS NOT NULL;
         CREATE TABLE IF NOT EXISTS {marker} (migrated INTEGER DEFAULT 1);
         INSERT INTO {marker} VALUES (1);"
    )) {
        log::warn!("Body cache invalidation failed: {}", e);
    }
}

/// One-shot migration: delete per-mailbox Email state keys.
///
/// Email/changes is account-global (RFC 8620 §5.2), but we previously stored
/// state tokens as "Email:{mailbox_id}". This caused redundant syncs and
/// messages "disappearing" from folder views. Delete the stale keys so the
/// next sync falls through to a full resync with the correct "Email" key.
fn migrate_email_state_to_global(conn: &Connection) {
    let already_done: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='_email_state_v2')",
            [],
            |row| row.get(0),
        )
        .unwrap_or(false);

    if already_done {
        return;
    }

    log::info!("Migrating Email state from per-mailbox to account-global");
    if let Err(e) = conn.execute_batch(
        "DELETE FROM sync_state WHERE resource LIKE 'Email:%';
         CREATE TABLE IF NOT EXISTS _email_state_v2 (migrated INTEGER DEFAULT 1);
         INSERT INTO _email_state_v2 VALUES (1);",
    ) {
        log::warn!("Email state migration failed: {}", e);
    }
}

/// One-shot migration: create the `message_mailboxes` junction table and backfill
/// from the existing `messages.mailbox_id` column.
///
/// JMAP `mailboxIds` is `Record<Id, Boolean>` — a message can be in multiple
/// mailboxes. The junction table stores the full truth. The old `mailbox_id`
/// column is kept (nullable) but no longer authoritative.
fn migrate_message_mailboxes(conn: &Connection) {
    let already_done: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='message_mailboxes')",
            [],
            |row| row.get(0),
        )
        .unwrap_or(false);

    if already_done {
        return;
    }

    log::info!("Creating message_mailboxes junction table and backfilling");
    if let Err(e) = conn.execute_batch(
        "CREATE TABLE message_mailboxes (
            account_id TEXT NOT NULL,
            email_id TEXT NOT NULL,
            mailbox_id TEXT NOT NULL,
            PRIMARY KEY (account_id, email_id, mailbox_id),
            FOREIGN KEY (account_id, email_id) REFERENCES messages(account_id, email_id) ON DELETE CASCADE
        );
        CREATE INDEX idx_msg_mbox_lookup ON message_mailboxes(account_id, mailbox_id);
        INSERT OR IGNORE INTO message_mailboxes (account_id, email_id, mailbox_id)
            SELECT account_id, email_id, mailbox_id FROM messages WHERE mailbox_id IS NOT NULL;"
    ) {
        log::warn!("message_mailboxes migration failed: {}", e);
    }
}

/// Drop `backfill_progress`: backfill now extends `mailbox_coverage` instead
/// of walking server positions.
fn drop_backfill_progress(conn: &Connection) {
    if let Err(e) = conn.execute_batch("DROP TABLE IF EXISTS backfill_progress") {
        log::warn!("dropping backfill_progress failed: {}", e);
    }
}

/// Create `mailbox_coverage`: how far down each mailbox the cache is complete.
///
/// `oldest_email_id` and `oldest_received_at` are both NULL (server reported the
/// mailbox empty) or both set. No row means the mailbox is uncovered.
fn migrate_mailbox_coverage(conn: &Connection) {
    if let Err(e) = conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS mailbox_coverage (
            account_id         TEXT NOT NULL,
            mailbox_id         TEXT NOT NULL,
            oldest_email_id    TEXT,
            oldest_received_at INTEGER,
            reached_end        INTEGER NOT NULL,
            PRIMARY KEY (account_id, mailbox_id)
        )",
    ) {
        log::warn!("mailbox_coverage migration failed: {}", e);
    }
}

/// Add `pending_op_at` column to messages for pending-op expiry.
///
/// When a pending_op is set, `pending_op_at` records the unix timestamp.
/// Ops older than a threshold are auto-reverted to prevent stuck state.
fn migrate_pending_op_at(conn: &Connection) {
    let already_done: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='_pending_op_at_v1')",
            [],
            |row| row.get(0),
        )
        .unwrap_or(false);

    if already_done {
        return;
    }

    log::info!("Adding pending_op_at column to messages");
    if let Err(e) = conn.execute_batch(
        "ALTER TABLE messages ADD COLUMN pending_op_at INTEGER;
         UPDATE messages SET pending_op_at = strftime('%s', 'now') WHERE pending_op IS NOT NULL;
         CREATE TABLE IF NOT EXISTS _pending_op_at_v1 (migrated INTEGER DEFAULT 1);
         INSERT INTO _pending_op_at_v1 VALUES (1);",
    ) {
        log::warn!("pending_op_at migration failed: {}", e);
    }
}

/// Add `folders.parent_id`. Cached folders have no parent yet, so drop the
/// `Mailbox` state: the next sync fetches every mailbox and fills it in.
fn migrate_folder_parent_id(conn: &Connection) {
    let already_done: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='_folder_parent_id_v1')",
            [],
            |row| row.get(0),
        )
        .unwrap_or(false);

    if already_done {
        return;
    }

    log::info!("Adding parent_id column to folders");
    if let Err(e) = conn.execute_batch(
        "ALTER TABLE folders ADD COLUMN parent_id TEXT;
         DELETE FROM sync_state WHERE resource = 'Mailbox';
         CREATE TABLE IF NOT EXISTS _folder_parent_id_v1 (migrated INTEGER DEFAULT 1);
         INSERT INTO _folder_parent_id_v1 VALUES (1);",
    ) {
        log::warn!("folder parent_id migration failed: {}", e);
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::{run_migrations, SCHEMA};

    #[test]
    fn schema_creates_cleanly() {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        conn.execute_batch(SCHEMA).expect("create schema");
        run_migrations(&conn);

        // Verify tables exist
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('folders', 'messages', 'attachments')",
                [],
                |row| row.get(0),
            )
            .expect("count tables");
        assert_eq!(count, 3);
    }

    #[test]
    fn fts_triggers_work() {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        conn.execute_batch(SCHEMA).expect("create schema");
        run_migrations(&conn);

        // Insert a folder first (FK constraint)
        conn.execute(
            "INSERT INTO folders (account_id, path, name, mailbox_id, unread_count, total_count) VALUES ('a', 'INBOX', 'INBOX', 'mb1', 0, 1)",
            [],
        ).expect("insert folder");

        // Insert a message
        conn.execute(
            "INSERT INTO messages (account_id, email_id, mailbox_id, subject, sender, date, timestamp, body_rendered)
             VALUES ('a', 'e1', 'mb1', 'searchneedle', 'sender@example.com', '2026-01-01', 1000, 'body text')",
            [],
        ).expect("insert message");

        // FTS should find it
        let hits: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM message_fts WHERE message_fts MATCH 'searchneedle'",
                [],
                |row| row.get(0),
            )
            .expect("query fts");
        assert_eq!(hits, 1);
    }

    #[test]
    fn body_cache_is_dropped_once_per_render_version() {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        conn.execute_batch(SCHEMA).expect("create schema");
        conn.execute(
            "INSERT INTO folders (account_id, path, name, mailbox_id, unread_count, total_count) VALUES ('a', 'INBOX', 'INBOX', 'mb1', 0, 1)",
            [],
        ).expect("insert folder");
        let body_count = |conn: &Connection| -> i64 {
            conn.query_row(
                "SELECT COUNT(*) FROM messages WHERE body_markdown IS NOT NULL",
                [],
                |row| row.get(0),
            )
            .expect("count bodies")
        };
        let insert = |conn: &Connection, id: &str| {
            conn.execute(
                "INSERT INTO messages (account_id, email_id, mailbox_id, subject, sender, date, timestamp, body_rendered, body_markdown)
                 VALUES ('a', ?1, 'mb1', 's', 'f', 'd', 1, 'old', 'old')",
                [id],
            )
            .expect("insert message");
        };

        insert(&conn, "e1");
        run_migrations(&conn);
        assert_eq!(
            body_count(&conn),
            0,
            "bodies from an older render are dropped"
        );

        insert(&conn, "e2");
        run_migrations(&conn);
        assert_eq!(body_count(&conn), 1, "bodies rendered since are kept");
    }

    #[test]
    fn email_state_migration_cleans_stale_keys() {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        conn.execute_batch(SCHEMA).expect("create schema");
        // Run migrations except the email state one — manually set up stale keys
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS sync_state (
                account_id TEXT NOT NULL,
                resource TEXT NOT NULL,
                state TEXT NOT NULL,
                PRIMARY KEY (account_id, resource)
            )",
        )
        .expect("create sync_state");

        // Insert stale per-mailbox keys and a valid Mailbox key
        conn.execute("INSERT INTO sync_state VALUES ('a', 'Email:mb1', 's1')", [])
            .expect("insert Email:mb1");
        conn.execute("INSERT INTO sync_state VALUES ('a', 'Email:mb2', 's2')", [])
            .expect("insert Email:mb2");
        conn.execute("INSERT INTO sync_state VALUES ('a', 'Mailbox', 's3')", [])
            .expect("insert Mailbox");

        // Run the migration
        super::migrate_email_state_to_global(&conn);

        // Stale Email:* keys should be gone
        let email_keys: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_state WHERE resource LIKE 'Email:%'",
                [],
                |row| row.get(0),
            )
            .expect("count email keys");
        assert_eq!(email_keys, 0, "stale Email:* keys should be deleted");

        // Mailbox key should survive
        let mailbox_state: String = conn
            .query_row(
                "SELECT state FROM sync_state WHERE resource = 'Mailbox'",
                [],
                |row| row.get(0),
            )
            .expect("mailbox state");
        assert_eq!(mailbox_state, "s3");
    }
}
