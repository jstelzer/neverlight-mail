//! The thread list's index (#142): each mailbox's threads with the newest
//! time any of their emails arrived in it, so a page of the list is an index
//! range scan instead of grouping the whole mailbox.
//!
//! `mailbox_threads` holds one row per (account, mailbox, thread key), the
//! thread key being `COALESCE(thread_id, email_id)` as everywhere else, and
//! `latest_ts` the newest `timestamp` of the thread's emails in that mailbox.
//! Triggers keep it, so no write path can forget to:
//!
//! - `message_mailboxes` carries a copy of its email's thread key and time
//!   (`thread_key`, `received_at`), filled in when the row is inserted and
//!   rewritten when the email's `thread_id` or `timestamp` changes;
//! - every insert, update or delete of a `message_mailboxes` row recomputes
//!   the one thread it was in, and the one it is in now. A delete (direct, or
//!   cascaded from `messages`) still has the row's own copy, so it needs no
//!   lookup.
//!
//! Recomputing a thread reads only that thread's rows in that mailbox
//! (`idx_msg_mbox_thread`), so a write costs what it changes, not the
//! mailbox. A step that rebuilds `messages` must recreate
//! `messages_thread_index_au`.

use rusqlite::Transaction;

/// Recompute `mailbox_threads` for one thread in one mailbox: its row goes,
/// and comes back with the newest time if the thread still has an email
/// there. `a`, `m` and `k` are SQL expressions for the account, mailbox and
/// thread key (`OLD.…` or `NEW.…` in a trigger). A NULL key matches nothing.
fn recompute(a: &str, m: &str, k: &str) -> String {
    format!(
        "DELETE FROM mailbox_threads
             WHERE account_id = {a} AND mailbox_id = {m} AND thread_key = {k};
         INSERT INTO mailbox_threads (account_id, mailbox_id, thread_key, latest_ts)
             SELECT {a}, {m}, {k}, MAX(received_at) FROM message_mailboxes
             WHERE account_id = {a} AND mailbox_id = {m} AND thread_key = {k}
             HAVING COUNT(*) > 0;"
    )
}

/// Cache step 7: the thread list's index, filled from what's cached.
pub(super) fn add_thread_index(tx: &Transaction) -> rusqlite::Result<()> {
    if super::schema::has_table(tx, "main", "mailbox_threads")? {
        return Ok(());
    }
    tx.execute_batch(&format!(
        "ALTER TABLE message_mailboxes ADD COLUMN thread_key TEXT;
         ALTER TABLE message_mailboxes ADD COLUMN received_at INTEGER;
         UPDATE message_mailboxes SET (thread_key, received_at) = (
             SELECT COALESCE(m.thread_id, m.email_id), m.timestamp FROM messages m
             WHERE m.account_id = message_mailboxes.account_id
               AND m.email_id = message_mailboxes.email_id);
         CREATE INDEX idx_msg_mbox_thread
             ON message_mailboxes(account_id, mailbox_id, thread_key, received_at);

         CREATE TABLE mailbox_threads (
             account_id TEXT NOT NULL,
             mailbox_id TEXT NOT NULL,
             thread_key TEXT NOT NULL,
             latest_ts  INTEGER NOT NULL,
             PRIMARY KEY (account_id, mailbox_id, thread_key)
         );
         CREATE INDEX idx_mailbox_threads_page
             ON mailbox_threads(account_id, mailbox_id, latest_ts DESC, thread_key);
         INSERT INTO mailbox_threads (account_id, mailbox_id, thread_key, latest_ts)
             SELECT account_id, mailbox_id, thread_key, MAX(received_at)
             FROM message_mailboxes WHERE thread_key IS NOT NULL
             GROUP BY account_id, mailbox_id, thread_key;

         -- A new membership row takes its email's thread key and time; that
         -- update recomputes the thread (message_mailboxes_thread_au).
         CREATE TRIGGER message_mailboxes_thread_ai AFTER INSERT ON message_mailboxes BEGIN
             UPDATE message_mailboxes SET (thread_key, received_at) = (
                 SELECT COALESCE(m.thread_id, m.email_id), m.timestamp FROM messages m
                 WHERE m.account_id = NEW.account_id AND m.email_id = NEW.email_id)
             WHERE account_id = NEW.account_id AND email_id = NEW.email_id
               AND mailbox_id = NEW.mailbox_id;
         END;
         CREATE TRIGGER message_mailboxes_thread_au AFTER UPDATE ON message_mailboxes BEGIN
             {old}
             {new}
         END;
         CREATE TRIGGER message_mailboxes_thread_ad AFTER DELETE ON message_mailboxes BEGIN
             {old}
         END;
         -- An email moved to another thread, or re-dated: its membership
         -- rows follow, and recompute both threads.
         CREATE TRIGGER messages_thread_index_au AFTER UPDATE OF thread_id, timestamp ON messages
         WHEN OLD.thread_id IS NOT NEW.thread_id OR OLD.timestamp IS NOT NEW.timestamp BEGIN
             UPDATE message_mailboxes
                 SET thread_key = COALESCE(NEW.thread_id, NEW.email_id), received_at = NEW.timestamp
                 WHERE account_id = NEW.account_id AND email_id = NEW.email_id;
         END;",
        old = recompute("OLD.account_id", "OLD.mailbox_id", "OLD.thread_key"),
        new = recompute("NEW.account_id", "NEW.mailbox_id", "NEW.thread_key"),
    ))
}

#[cfg(test)]
#[path = "thread_index_tests.rs"]
mod tests;
