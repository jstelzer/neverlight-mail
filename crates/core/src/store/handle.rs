use super::error::{sqlite, CacheError};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use tokio::sync::{mpsc, oneshot};

use super::commands::CacheCmd;
use super::dispatch;
use super::schema::{attach_drafts, migrate, move_aside};
use crate::models::{
    AttachmentData, CachedThreadPage, Coverage, FetchedThreadPage, Folder, MessageSummary,
    ThreadCursor, ThreadPageRequest, ThreadSummary,
};

// ---------------------------------------------------------------------------
// CacheHandle — Clone + Send + Sync async facade
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct CacheHandle {
    tx: mpsc::UnboundedSender<CacheCmd>,
}

impl CacheHandle {
    /// Open (or create) the cache database and spawn the background thread.
    pub fn open(app_id: &str) -> Result<Self, CacheError> {
        Self::open_in(&Self::resolve_path()?, app_id)
    }

    /// `open`, with `cache-<app>.db` and `drafts-<app>.db` in `db_path`.
    pub(super) fn open_in(db_path: &Path, app_id: &str) -> Result<Self, CacheError> {
        std::fs::create_dir_all(db_path)
            .map_err(|e| CacheError::Open(format!("Failed to create cache dir: {e}")))?;
        let db_file = db_path.join(format!("cache-{app_id}.db"));
        let mut conn = match Self::open_file(&db_file) {
            Ok(conn) => conn,
            // Everything in it can be fetched again: keep the file, start empty.
            Err(e @ (CacheError::Migration { .. } | CacheError::NewerSchema { .. })) => {
                let aside = move_aside(&db_file)?;
                log::error!(
                    "{e}; moved the cache to {} and starting fresh",
                    aside.display()
                );
                Self::open_file(&db_file)?
            }
            Err(e) => return Err(e),
        };
        let drafts_file = db_path.join(format!("drafts-{app_id}.db"));
        attach_drafts(&mut conn, &drafts_file.to_string_lossy())?;
        Self::start(conn)
    }

    fn open_file(db_file: &Path) -> Result<Connection, CacheError> {
        let mut conn = Connection::open(db_file).map_err(sqlite("Failed to open cache db"))?;
        Self::prepare(&mut conn)?;
        Ok(conn)
    }

    /// Open an empty, throwaway cache that lives only as long as the handle.
    /// For tests and for running without a persistent cache.
    pub fn open_in_memory() -> Result<Self, CacheError> {
        let mut conn =
            Connection::open_in_memory().map_err(sqlite("Failed to open in-memory cache"))?;
        Self::prepare(&mut conn)?;
        attach_drafts(&mut conn, ":memory:")?;
        Self::start(conn)
    }

    /// Pragmas, then the schema migrations.
    fn prepare(conn: &mut Connection) -> Result<(), CacheError> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;\
             PRAGMA journal_mode = WAL;\
             PRAGMA busy_timeout = 5000;",
        )
        .map_err(sqlite("Failed to set cache pragmas"))?;
        migrate(conn)
    }

    fn start(conn: Connection) -> Result<Self, CacheError> {
        let (tx, rx) = mpsc::unbounded_channel();

        std::thread::Builder::new()
            .name("neverlight-mail-cache".into())
            .spawn(move || dispatch::run_loop(conn, rx))
            .map_err(|e| CacheError::Open(format!("Failed to spawn cache thread: {e}")))?;

        Ok(CacheHandle { tx })
    }

    /// Send a command to the cache thread and wait for its reply.
    pub(super) async fn ask<T>(
        &self,
        command: impl FnOnce(oneshot::Sender<Result<T, CacheError>>) -> CacheCmd,
    ) -> Result<T, CacheError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(command(reply))
            .map_err(|_| CacheError::Closed)?;
        rx.await.map_err(|_| CacheError::Closed)?
    }

    fn resolve_path() -> Result<PathBuf, CacheError> {
        let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
        Ok(base.join("neverlight-mail"))
    }

    // -- async methods -------------------------------------------------------

    pub async fn save_folders(
        &self,
        account_id: String,
        folders: Vec<Folder>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SaveFolders {
            account_id,
            folders,
            reply,
        })
        .await
    }

    pub async fn load_folders(&self, account_id: String) -> Result<Vec<Folder>, CacheError> {
        self.ask(|reply| CacheCmd::LoadFolders { account_id, reply })
            .await
    }

    pub async fn save_messages(
        &self,
        account_id: String,
        mailbox_id: String,
        messages: Vec<MessageSummary>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SaveMessages {
            account_id,
            mailbox_id,
            messages,
            reply,
        })
        .await
    }

    /// One page of a mailbox's thread list, continuing strictly after `after`.
    pub async fn load_threads(
        &self,
        account_id: String,
        mailbox_id: String,
        after: Option<ThreadCursor>,
        limit: u32,
    ) -> Result<CachedThreadPage, CacheError> {
        self.ask(|reply| CacheCmd::LoadThreads {
            account_id,
            mailbox_id,
            after,
            limit,
            reply,
        })
        .await
    }

    /// How far down `mailbox_id` the cache is complete.
    pub async fn get_coverage(
        &self,
        account_id: String,
        mailbox_id: String,
    ) -> Result<Coverage, CacheError> {
        self.ask(|reply| CacheCmd::GetCoverage {
            account_id,
            mailbox_id,
            reply,
        })
        .await
    }

    /// Atomic: save a fetched thread page, update coverage, seed `Email` state.
    pub async fn save_thread_page(
        &self,
        account_id: String,
        mailbox_id: String,
        request: ThreadPageRequest,
        page: FetchedThreadPage,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SaveThreadPage {
            account_id,
            mailbox_id,
            request,
            page,
            reply,
        })
        .await
    }

    /// Forget all coverage, mailbox membership, and `Email` state for the
    /// account (after `cannotCalculateChanges`).
    pub async fn reset_coverage(&self, account_id: String) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::ResetCoverage { account_id, reply })
            .await
    }

    /// A thread's cached emails for the conversation view, oldest first.
    pub async fn load_conversation(
        &self,
        account_id: String,
        thread_id: String,
        viewed_mailbox_id: String,
    ) -> Result<Vec<MessageSummary>, CacheError> {
        self.ask(|reply| CacheCmd::LoadConversation {
            account_id,
            thread_id,
            viewed_mailbox_id,
            reply,
        })
        .await
    }

    /// Atomic: save a thread's emails as the server reported them and remove
    /// cached emails of the thread the server no longer has.
    pub async fn save_conversation(
        &self,
        account_id: String,
        thread_id: String,
        messages: Vec<MessageSummary>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SaveConversation {
            account_id,
            thread_id,
            messages,
            reply,
        })
        .await
    }

    /// One row of `mailbox_id`'s thread list as the cache has it now
    /// (pending flag changes included), or `None` if the thread has no
    /// cached email in that mailbox.
    pub async fn load_thread_row(
        &self,
        account_id: String,
        mailbox_id: String,
        thread_id: String,
    ) -> Result<Option<ThreadSummary>, CacheError> {
        self.ask(|reply| CacheCmd::LoadThreadRow {
            account_id,
            mailbox_id,
            thread_id,
            reply,
        })
        .await
    }

    pub async fn load_body(
        &self,
        account_id: String,
        email_id: String,
    ) -> Result<Option<(String, String, Vec<AttachmentData>)>, CacheError> {
        self.ask(|reply| CacheCmd::LoadBody {
            account_id,
            email_id,
            reply,
        })
        .await
    }

    pub async fn save_body(
        &self,
        account_id: String,
        email_id: String,
        body_markdown: String,
        body_plain: String,
        attachments: Vec<AttachmentData>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SaveBody {
            account_id,
            email_id,
            body_markdown,
            body_plain,
            attachments,
            reply,
        })
        .await
    }

    pub async fn update_flags(
        &self,
        account_id: String,
        email_id: String,
        flags_local: u8,
        pending_op: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::UpdateFlags {
            account_id,
            email_id,
            flags_local,
            pending_op,
            reply,
        })
        .await
    }

    pub async fn clear_pending_op(
        &self,
        account_id: String,
        email_id: String,
        flags_server: u8,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::ClearPendingOp {
            account_id,
            email_id,
            flags_server,
            reply,
        })
        .await
    }

    pub async fn revert_pending_op(
        &self,
        account_id: String,
        email_id: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::RevertPendingOp {
            account_id,
            email_id,
            reply,
        })
        .await
    }

    pub async fn remove_message(
        &self,
        account_id: String,
        email_id: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::RemoveMessage {
            account_id,
            email_id,
            reply,
        })
        .await
    }

    /// Upsert folders without pruning absent ones (delta sync).
    pub async fn upsert_folders(
        &self,
        account_id: String,
        folders: Vec<Folder>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::UpsertFolders {
            account_id,
            folders,
            reply,
        })
        .await
    }

    /// Remove specific folders by mailbox ID, cascading to messages and attachments.
    pub async fn remove_folders(
        &self,
        account_id: String,
        mailbox_ids: Vec<String>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::RemoveFolders {
            account_id,
            mailbox_ids,
            reply,
        })
        .await
    }

    pub async fn remove_account(&self, account_id: String) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::RemoveAccount { account_id, reply })
            .await
    }

    pub async fn get_state(
        &self,
        account_id: String,
        resource: String,
    ) -> Result<Option<String>, CacheError> {
        self.ask(|reply| CacheCmd::GetState {
            account_id,
            resource,
            reply,
        })
        .await
    }

    pub async fn set_state(
        &self,
        account_id: String,
        resource: String,
        state: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SetState {
            account_id,
            resource,
            state,
            reply,
        })
        .await
    }

    /// How many emails the cache holds in `mailbox_id`.
    pub async fn count_mailbox_emails(
        &self,
        account_id: String,
        mailbox_id: String,
    ) -> Result<u32, CacheError> {
        self.ask(|reply| CacheCmd::CountMailboxEmails {
            account_id,
            mailbox_id,
            reply,
        })
        .await
    }

    /// Atomic: save folders + set sync state in one transaction.
    pub async fn save_folders_and_set_state(
        &self,
        account_id: String,
        folders: Vec<Folder>,
        resource: String,
        state: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SaveFoldersAndSetState {
            account_id,
            folders,
            resource,
            state,
            reply,
        })
        .await
    }

    /// Atomic: upsert + remove folders + set sync state.
    pub async fn delta_folders_and_set_state(
        &self,
        account_id: String,
        upsert: Vec<Folder>,
        remove_ids: Vec<String>,
        resource: String,
        state: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::DeltaFoldersAndSetState {
            account_id,
            upsert,
            remove_ids,
            resource,
            state,
            reply,
        })
        .await
    }

    /// Atomic: remove destroyed + save created/updated + set state.
    pub async fn delta_email_batch(
        &self,
        account_id: String,
        remove_ids: Vec<String>,
        save_groups: Vec<(String, Vec<MessageSummary>)>,
        resource: String,
        state: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::DeltaEmailBatch {
            account_id,
            remove_ids,
            save_groups,
            resource,
            state,
            reply,
        })
        .await
    }

    /// Expire pending ops older than `max_age_secs`.
    pub async fn expire_pending_ops(
        &self,
        account_id: String,
        max_age_secs: i64,
    ) -> Result<u64, CacheError> {
        self.ask(|reply| CacheCmd::ExpirePendingOps {
            account_id,
            max_age_secs,
            reply,
        })
        .await
    }

    pub async fn search(
        &self,
        account_id: String,
        query: String,
    ) -> Result<Vec<MessageSummary>, CacheError> {
        self.ask(|reply| CacheCmd::Search {
            account_id,
            query,
            reply,
        })
        .await
    }
}
