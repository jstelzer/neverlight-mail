//! Per-mailbox cache coverage and thread-page saves.
//!
//! Coverage records how far down a mailbox the cache is complete. See
//! `models::Coverage` for the invariant and `docs/plan.md` Phase 5b.

use super::error::{CacheError, sqlite};
use rusqlite::{Connection, Transaction};

use super::message_queries::save_messages_in_tx;
use super::state_base::{Saved, StateBase, still_at};
use crate::engine::models::{
    Coverage, CoverageEnd, CoverageMark, FetchedThreadPage, ThreadPageRequest,
};

pub(super) fn do_get_coverage(
    conn: &Connection,
    account_id: &str,
    mailbox_id: &str,
) -> Result<Coverage, CacheError> {
    let row = conn.query_row(
        "SELECT oldest_email_id, oldest_received_at, reached_end FROM mailbox_coverage
         WHERE account_id = ?1 AND mailbox_id = ?2",
        rusqlite::params![account_id, mailbox_id],
        |row| {
            Ok((
                row.get::<_, Option<String>>("oldest_email_id")?,
                row.get::<_, Option<i64>>("oldest_received_at")?,
                row.get::<_, i64>("reached_end")?,
            ))
        },
    );
    let (email_id, received_at, reached_end) = match row {
        Ok(r) => r,
        Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(Coverage::Uncovered),
        Err(e) => return Err(sqlite("get_coverage error")(e)),
    };

    let oldest = match (email_id, received_at) {
        (Some(email_id), Some(received_at)) => Some(CoverageMark {
            email_id,
            received_at,
        }),
        (None, None) => None,
        _ => {
            return Err(CacheError::Invalid(
                "get_coverage: half-set oldest mark".into(),
            ));
        }
    };
    let end = if reached_end != 0 {
        CoverageEnd::Reached
    } else {
        CoverageEnd::MoreOnServer
    };
    Ok(Coverage::Covered { oldest, end })
}

fn write_coverage_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
    mailbox_id: &str,
    oldest: Option<&CoverageMark>,
    end: CoverageEnd,
) -> Result<(), CacheError> {
    tx.execute(
        "INSERT INTO mailbox_coverage
             (account_id, mailbox_id, oldest_email_id, oldest_received_at, reached_end)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(account_id, mailbox_id) DO UPDATE SET
             oldest_email_id = excluded.oldest_email_id,
             oldest_received_at = excluded.oldest_received_at,
             reached_end = excluded.reached_end",
        rusqlite::params![
            account_id,
            mailbox_id,
            oldest.map(|m| m.email_id.as_str()),
            oldest.map(|m| m.received_at),
            i64::from(end == CoverageEnd::Reached),
        ],
    )
    .map_err(sqlite("set_coverage error"))?;
    Ok(())
}

/// Coverage after applying a fetched page to the existing coverage.
fn next_coverage(
    existing: Coverage,
    request: ThreadPageRequest,
    page: &FetchedThreadPage,
) -> Result<(Option<CoverageMark>, CoverageEnd), CacheError> {
    match request {
        ThreadPageRequest::Head => Ok((page.oldest.clone(), page.end)),
        ThreadPageRequest::OlderThan(_) => {
            let Coverage::Covered { oldest, .. } = existing else {
                return Err(CacheError::Invalid(
                    "save_thread_page: OlderThan page for an uncovered mailbox".into(),
                ));
            };
            let oldest = match (oldest, page.oldest.clone()) {
                (Some(old), Some(new)) if new.received_at < old.received_at => Some(new),
                (Some(old), _) => Some(old),
                (None, new) => new,
            };
            Ok((oldest, page.end))
        }
    }
}

/// Atomic: save every email of the page, update the mailbox's coverage, and
/// seed the account's `Email` state if none is stored yet.
///
/// The state is only seeded, never replaced: an existing state may be older
/// than this page, and replacing it would skip changes in other mailboxes.
/// Re-delivering changes for emails saved here is a harmless upsert.
pub(super) fn do_save_thread_page(
    conn: &Connection,
    account_id: &str,
    mailbox_id: &str,
    request: ThreadPageRequest,
    page: &FetchedThreadPage,
    base: &StateBase,
) -> Result<Saved, CacheError> {
    let existing = do_get_coverage(conn, account_id, mailbox_id)?;
    let (oldest, end) = next_coverage(existing, request, page)?;

    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;
    if !still_at(&tx, account_id, "Email", base)? {
        return Ok(Saved::Stale);
    }

    save_messages_in_tx(&tx, account_id, &page.messages)?;

    write_coverage_in_tx(&tx, account_id, mailbox_id, oldest.as_ref(), end)?;

    if let Some(state) = &page.email_state {
        tx.execute(
            "INSERT OR IGNORE INTO sync_state (account_id, resource, state) VALUES (?1, 'Email', ?2)",
            rusqlite::params![account_id, state.0],
        )
        .map_err(sqlite("seed Email state error"))?;
    }

    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(Saved::Written)
}

/// Atomic: forget every cached email of the account (with its body and
/// attachments), all coverage, membership, and the `Email` state.
///
/// Used when `Email/changes` can't be calculated: the cache can no longer
/// vouch for any email it holds. Kept rows would be claimed by the state the
/// next page seeds, refetched or not, and an email changed or deleted on the
/// server meanwhile would stay stale for good, a deleted one in search
/// (#274, `tla/Sync.tla`). Every email comes back as a new account's does.
pub(super) fn do_reset_coverage(conn: &Connection, account_id: &str) -> Result<(), CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;
    tx.execute(
        "DELETE FROM mailbox_coverage WHERE account_id = ?1",
        [account_id],
    )
    .map_err(sqlite("reset_coverage error"))?;
    tx.execute(
        "DELETE FROM message_mailboxes WHERE account_id = ?1",
        [account_id],
    )
    .map_err(sqlite("reset_coverage membership error"))?;
    tx.execute(
        "DELETE FROM attachments WHERE account_id = ?1",
        [account_id],
    )
    .map_err(sqlite("reset_coverage attachments error"))?;
    tx.execute("DELETE FROM messages WHERE account_id = ?1", [account_id])
        .map_err(sqlite("reset_coverage messages error"))?;
    tx.execute(
        "DELETE FROM sync_state WHERE account_id = ?1 AND resource = 'Email'",
        [account_id],
    )
    .map_err(sqlite("reset_coverage state error"))?;
    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(())
}

/// How many emails the cache holds in `mailbox_id`.
pub(super) fn do_count_mailbox_emails(
    conn: &Connection,
    account_id: &str,
    mailbox_id: &str,
) -> Result<u32, CacheError> {
    conn.query_row(
        "SELECT COUNT(*) AS emails FROM message_mailboxes
         WHERE account_id = ?1 AND mailbox_id = ?2",
        rusqlite::params![account_id, mailbox_id],
        |row| row.get("emails"),
    )
    .map_err(sqlite("count_mailbox_emails error"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::models::MessageSummary;
    use crate::engine::store::folder_queries::{do_get_state, do_set_state};
    use crate::engine::store::test_support::{ACCOUNT, email, setup_conn};
    use crate::engine::types::State;

    fn page(
        messages: Vec<MessageSummary>,
        oldest: Option<(&str, i64)>,
        end: CoverageEnd,
    ) -> FetchedThreadPage {
        FetchedThreadPage {
            messages,
            oldest: oldest.map(|(email_id, received_at)| CoverageMark {
                email_id: email_id.to_string(),
                received_at,
            }),
            end,
            email_state: Some(State("s-page".into())),
        }
    }

    fn covered(oldest: Option<(&str, i64)>, end: CoverageEnd) -> Coverage {
        Coverage::Covered {
            oldest: oldest.map(|(email_id, received_at)| CoverageMark {
                email_id: email_id.to_string(),
                received_at,
            }),
            end,
        }
    }

    #[test]
    fn mailbox_starts_uncovered() {
        let conn = setup_conn();
        assert_eq!(
            do_get_coverage(&conn, ACCOUNT, "inbox").expect("get"),
            Coverage::Uncovered
        );
    }

    #[test]
    fn head_page_sets_coverage() {
        let conn = setup_conn();
        let p = page(
            vec![
                email("e2", "t2", &["inbox"], 200),
                email("e1", "t1", &["inbox"], 100),
            ],
            Some(("e1", 100)),
            CoverageEnd::MoreOnServer,
        );
        do_save_thread_page(
            &conn,
            ACCOUNT,
            "inbox",
            ThreadPageRequest::Head,
            &p,
            &StateBase::current(&conn, ACCOUNT, "Email"),
        )
        .expect("save");

        assert_eq!(
            do_get_coverage(&conn, ACCOUNT, "inbox").expect("get"),
            covered(Some(("e1", 100)), CoverageEnd::MoreOnServer)
        );
    }

    #[test]
    fn empty_head_page_is_covered_and_complete() {
        let conn = setup_conn();
        let p = page(vec![], None, CoverageEnd::Reached);
        do_save_thread_page(
            &conn,
            ACCOUNT,
            "inbox",
            ThreadPageRequest::Head,
            &p,
            &StateBase::current(&conn, ACCOUNT, "Email"),
        )
        .expect("save");
        assert_eq!(
            do_get_coverage(&conn, ACCOUNT, "inbox").expect("get"),
            covered(None, CoverageEnd::Reached)
        );
    }

    #[test]
    fn older_page_extends_coverage_downward() {
        let conn = setup_conn();
        let head = page(
            vec![email("e2", "t2", &["inbox"], 200)],
            Some(("e2", 200)),
            CoverageEnd::MoreOnServer,
        );
        do_save_thread_page(
            &conn,
            ACCOUNT,
            "inbox",
            ThreadPageRequest::Head,
            &head,
            &StateBase::current(&conn, ACCOUNT, "Email"),
        )
        .expect("head");

        let older = page(
            vec![email("e1", "t1", &["inbox"], 100)],
            Some(("e1", 100)),
            CoverageEnd::Reached,
        );
        do_save_thread_page(
            &conn,
            ACCOUNT,
            "inbox",
            ThreadPageRequest::OlderThan(200),
            &older,
            &StateBase::current(&conn, ACCOUNT, "Email"),
        )
        .expect("older");

        assert_eq!(
            do_get_coverage(&conn, ACCOUNT, "inbox").expect("get"),
            covered(Some(("e1", 100)), CoverageEnd::Reached)
        );
    }

    #[test]
    fn older_page_never_moves_coverage_up() {
        let conn = setup_conn();
        let head = page(vec![], Some(("e1", 100)), CoverageEnd::MoreOnServer);
        do_save_thread_page(
            &conn,
            ACCOUNT,
            "inbox",
            ThreadPageRequest::Head,
            &head,
            &StateBase::current(&conn, ACCOUNT, "Email"),
        )
        .expect("head");

        // Boundary-second re-fetch returns only the thread we already had.
        let again = page(vec![], Some(("e1b", 100)), CoverageEnd::MoreOnServer);
        do_save_thread_page(
            &conn,
            ACCOUNT,
            "inbox",
            ThreadPageRequest::OlderThan(100),
            &again,
            &StateBase::current(&conn, ACCOUNT, "Email"),
        )
        .expect("again");

        assert_eq!(
            do_get_coverage(&conn, ACCOUNT, "inbox").expect("get"),
            covered(Some(("e1", 100)), CoverageEnd::MoreOnServer)
        );
    }

    #[test]
    fn older_page_on_uncovered_mailbox_is_rejected() {
        let conn = setup_conn();
        let p = page(vec![], None, CoverageEnd::Reached);
        let result = do_save_thread_page(
            &conn,
            ACCOUNT,
            "inbox",
            ThreadPageRequest::OlderThan(100),
            &p,
            &StateBase::current(&conn, ACCOUNT, "Email"),
        );
        assert!(result.is_err());
    }

    #[test]
    fn page_save_seeds_but_never_replaces_email_state() {
        let conn = setup_conn();
        let p = page(vec![], None, CoverageEnd::Reached);
        do_save_thread_page(
            &conn,
            ACCOUNT,
            "inbox",
            ThreadPageRequest::Head,
            &p,
            &StateBase::current(&conn, ACCOUNT, "Email"),
        )
        .expect("save");
        assert_eq!(
            do_get_state(&conn, ACCOUNT, "Email").expect("state"),
            Some("s-page".into())
        );

        do_set_state(&conn, ACCOUNT, "Email", "s-delta").expect("set");
        do_save_thread_page(
            &conn,
            ACCOUNT,
            "sent",
            ThreadPageRequest::Head,
            &p,
            &StateBase::current(&conn, ACCOUNT, "Email"),
        )
        .expect("save");
        assert_eq!(
            do_get_state(&conn, ACCOUNT, "Email").expect("state"),
            Some("s-delta".into())
        );
    }

    #[test]
    fn page_save_records_membership_in_every_mailbox() {
        let conn = setup_conn();
        let p = page(
            vec![
                email("e1", "t1", &["inbox"], 100),
                email("e2", "t1", &["sent"], 150),
            ],
            Some(("e1", 100)),
            CoverageEnd::Reached,
        );
        do_save_thread_page(
            &conn,
            ACCOUNT,
            "inbox",
            ThreadPageRequest::Head,
            &p,
            &StateBase::current(&conn, ACCOUNT, "Email"),
        )
        .expect("save");

        let count = |mailbox| do_count_mailbox_emails(&conn, ACCOUNT, mailbox).expect("count");
        assert_eq!(count("inbox"), 1);
        assert_eq!(count("sent"), 1);
        assert_eq!(count("archive"), 0);
    }

    #[test]
    fn reset_coverage_forgets_coverage_membership_state_and_messages() {
        let conn = setup_conn();
        let p = page(
            vec![email("e1", "t1", &["inbox"], 100)],
            Some(("e1", 100)),
            CoverageEnd::Reached,
        );
        do_save_thread_page(
            &conn,
            ACCOUNT,
            "inbox",
            ThreadPageRequest::Head,
            &p,
            &StateBase::current(&conn, ACCOUNT, "Email"),
        )
        .expect("save");

        do_reset_coverage(&conn, ACCOUNT).expect("reset");
        assert_eq!(do_get_state(&conn, ACCOUNT, "Email").expect("state"), None);

        assert_eq!(
            do_get_coverage(&conn, ACCOUNT, "inbox").expect("get"),
            Coverage::Uncovered
        );
        let membership: i64 = conn
            .query_row(
                "SELECT COUNT(*) AS memberships FROM message_mailboxes WHERE account_id = ?1",
                [ACCOUNT],
                |r| r.get("memberships"),
            )
            .expect("count");
        assert_eq!(membership, 0);
        let messages: i64 = conn
            .query_row(
                "SELECT COUNT(*) AS messages FROM messages WHERE account_id = ?1",
                [ACCOUNT],
                |r| r.get("messages"),
            )
            .expect("count");
        assert_eq!(messages, 0, "#274: a kept email would be vouched for");
    }
}
