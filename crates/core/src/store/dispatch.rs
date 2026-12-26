use std::time::{Duration, Instant};

use rusqlite::Connection;
use tokio::sync::mpsc;

use super::accounts;
use super::body_queries;
use super::commands::{CacheCmd, Queued};
use super::contacts;
use super::coverage_queries;
use super::draft_copies;
use super::draft_sync;
use super::drafts;
use super::flag_queries;
use super::folder_queries;
use super::masked_emails;
use super::message_queries;
use super::outbox;
use super::search_queries;
use super::search_suggest;
use super::sent_from;
use super::thread_queries;

/// A command slower than this, queued plus run, is logged as a warning:
/// someone waited on it (#18). Every command is logged at debug.
const SLOW: Duration = Duration::from_millis(250);

pub(super) fn run_loop(conn: Connection, mut rx: mpsc::UnboundedReceiver<Queued>) {
    while let Some(Queued { cmd, sent }) = rx.blocking_recv() {
        let waited = sent.elapsed();
        let name = cmd.name();
        let started = Instant::now();
        run(&conn, cmd);
        let ran = started.elapsed();
        if waited + ran >= SLOW {
            log::warn!(
                "cache: {name} took {:?} ({waited:?} queued, {ran:?} running)",
                waited + ran
            );
        } else {
            log::debug!("cache: {name} queued {waited:?}, ran {ran:?}");
        }
    }
    log::debug!("Cache thread exiting");
}

/// Run one command on the cache's connection and send its reply.
fn run(conn: &Connection, cmd: CacheCmd) {
    match cmd {
        #[cfg(any(test, feature = "server-tests"))]
        CacheCmd::SaveFolders {
            account_id,
            folders,
            reply,
        } => {
            let _ = reply.send(folder_queries::do_save_folders(conn, &account_id, &folders));
        }
        CacheCmd::LoadFolders { account_id, reply } => {
            let _ = reply.send(folder_queries::do_load_folders(conn, &account_id));
        }
        #[cfg(any(test, feature = "server-tests"))]
        CacheCmd::SaveMessages {
            account_id,
            messages,
            reply,
        } => {
            let _ = reply.send(message_queries::do_save_messages(
                conn,
                &account_id,
                &messages,
            ));
        }
        CacheCmd::LoadBody {
            account_id,
            email_id,
            reply,
        } => {
            let _ = reply.send(body_queries::do_load_body(conn, &account_id, &email_id));
        }
        CacheCmd::SaveBody {
            account_id,
            email_id,
            body_markdown,
            body_plain,
            attachments,
            reply,
        } => {
            let _ = reply.send(body_queries::do_save_body(
                conn,
                &account_id,
                &email_id,
                &body_markdown,
                &body_plain,
                &attachments,
            ));
        }
        CacheCmd::UpdateFlags {
            account_id,
            email_id,
            flags_local,
            pending_op,
            reply,
        } => {
            let _ = reply.send(flag_queries::do_update_flags(
                conn,
                &account_id,
                &email_id,
                flags_local,
                &pending_op,
            ));
        }
        CacheCmd::ClearPendingOp {
            account_id,
            email_id,
            flags_server,
            base,
            reply,
        } => {
            let _ = reply.send(flag_queries::do_clear_pending_op(
                conn,
                &account_id,
                &email_id,
                flags_server,
                &base,
            ));
        }
        CacheCmd::RevertPendingOp {
            account_id,
            email_id,
            reply,
        } => {
            let _ = reply.send(flag_queries::do_revert_pending_op(
                conn,
                &account_id,
                &email_id,
            ));
        }
        CacheCmd::RemoveMessage {
            account_id,
            email_id,
            base,
            reply,
        } => {
            let _ = reply.send(message_queries::do_remove_message(
                conn,
                &account_id,
                &email_id,
                &base,
            ));
        }
        CacheCmd::CachedEmailIds {
            account_id,
            email_ids,
            reply,
        } => {
            let _ = reply.send(message_queries::do_cached_email_ids(
                conn,
                &account_id,
                &email_ids,
            ));
        }
        CacheCmd::Search {
            account_id,
            query,
            order,
            reply,
        } => {
            let _ = reply.send(search_queries::do_search(conn, &account_id, &query, order));
        }
        CacheCmd::Suggest {
            account_id,
            query,
            reply,
        } => {
            let _ = reply.send(search_suggest::do_suggest(conn, &account_id, &query));
        }
        CacheCmd::LoadThreads {
            account_id,
            mailbox_id,
            after,
            limit,
            reply,
        } => {
            let _ = reply.send(thread_queries::do_load_threads(
                conn,
                &account_id,
                &mailbox_id,
                after.as_ref(),
                limit,
            ));
        }
        CacheCmd::GetCoverage {
            account_id,
            mailbox_id,
            reply,
        } => {
            let _ = reply.send(coverage_queries::do_get_coverage(
                conn,
                &account_id,
                &mailbox_id,
            ));
        }
        CacheCmd::SaveThreadPage {
            account_id,
            mailbox_id,
            request,
            page,
            base,
            reply,
        } => {
            let _ = reply.send(coverage_queries::do_save_thread_page(
                conn,
                &account_id,
                &mailbox_id,
                request,
                &page,
                &base,
            ));
        }
        CacheCmd::ResetCoverage { account_id, reply } => {
            let _ = reply.send(coverage_queries::do_reset_coverage(conn, &account_id));
        }
        CacheCmd::LoadConversation {
            account_id,
            thread_id,
            viewed_mailbox_id,
            reply,
        } => {
            let _ = reply.send(thread_queries::do_load_conversation(
                conn,
                &account_id,
                &thread_id,
                &viewed_mailbox_id,
            ));
        }
        CacheCmd::SaveConversation {
            account_id,
            thread_id,
            messages,
            base,
            reply,
        } => {
            let _ = reply.send(thread_queries::do_save_conversation(
                conn,
                &account_id,
                &thread_id,
                &messages,
                &base,
            ));
        }
        CacheCmd::LoadThreadRow {
            account_id,
            mailbox_id,
            thread_id,
            reply,
        } => {
            let _ = reply.send(thread_queries::do_load_thread_row(
                conn,
                &account_id,
                &mailbox_id,
                &thread_id,
            ));
        }
        #[cfg(any(test, feature = "server-tests"))]
        CacheCmd::UpsertFolders {
            account_id,
            folders,
            reply,
        } => {
            let _ = reply.send(folder_queries::do_upsert_folders(
                conn,
                &account_id,
                &folders,
            ));
        }
        #[cfg(any(test, feature = "server-tests"))]
        CacheCmd::RemoveFolders {
            account_id,
            mailbox_ids,
            reply,
        } => {
            let _ = reply.send(folder_queries::do_remove_folders_by_id(
                conn,
                &account_id,
                &mailbox_ids,
            ));
        }
        CacheCmd::RemoveAccount { account_id, reply } => {
            let _ = reply.send(accounts::do_remove_account(conn, &account_id));
        }
        CacheCmd::GetState {
            account_id,
            resource,
            reply,
        } => {
            let _ = reply.send(folder_queries::do_get_state(conn, &account_id, &resource));
        }
        #[cfg(any(test, feature = "server-tests"))]
        CacheCmd::SetState {
            account_id,
            resource,
            state,
            reply,
        } => {
            let _ = reply.send(folder_queries::do_set_state(
                conn,
                &account_id,
                &resource,
                &state,
            ));
        }
        CacheCmd::CountMailboxEmails {
            account_id,
            mailbox_id,
            reply,
        } => {
            let _ = reply.send(coverage_queries::do_count_mailbox_emails(
                conn,
                &account_id,
                &mailbox_id,
            ));
        }
        CacheCmd::SaveFoldersAndSetState {
            account_id,
            folders,
            since,
            state,
            reply,
        } => {
            let _ = reply.send(folder_queries::do_save_folders_and_set_state(
                conn,
                &account_id,
                &folders,
                &since,
                &state,
            ));
        }
        CacheCmd::AdvanceState {
            account_id,
            resource,
            since,
            state,
            reply,
        } => {
            let _ = reply.send(folder_queries::do_advance_state(
                conn,
                &account_id,
                &resource,
                &since,
                &state,
            ));
        }
        CacheCmd::DeltaEmailBatch {
            created,
            account_id,
            remove_ids,
            messages,
            since,
            state,
            reply,
        } => {
            let _ = reply.send(message_queries::do_delta_email_batch(
                conn,
                &account_id,
                &remove_ids,
                &messages,
                &since,
                &state,
                created,
            ));
        }
        CacheCmd::SortedNew {
            account_id,
            email_ids,
            reply,
        } => {
            let _ = reply.send(super::pending_sort::sorted(conn, &account_id, &email_ids));
        }
        CacheCmd::ExpirePendingOps {
            account_id,
            max_age_secs,
            reply,
        } => {
            let _ = reply.send(flag_queries::do_expire_pending_ops(
                conn,
                &account_id,
                max_age_secs,
            ));
        }
        CacheCmd::Drafts(cmd) => drafts::run(conn, cmd),
        CacheCmd::DraftSync(cmd) => draft_sync::run(conn, cmd),
        CacheCmd::DraftCopy(cmd) => draft_copies::run(conn, cmd),
        CacheCmd::Outbox(cmd) => outbox::run(conn, cmd),
        CacheCmd::SentFrom(cmd) => sent_from::run(conn, cmd),
        CacheCmd::MaskedEmail(cmd) => masked_emails::run(conn, cmd),
        CacheCmd::Contact(cmd) => contacts::run(conn, cmd),
    }
}

#[cfg(test)]
#[path = "dispatch_tests.rs"]
mod tests;
