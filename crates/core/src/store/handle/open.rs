//! Opening the cache: the database file (moved aside if it can't be
//! migrated), the attached drafts database, the cache thread, and `ask`, which
//! every method uses to send a command and wait for the reply.

use crate::engine::store::error::{CacheError, sqlite};
use std::path::{Path, PathBuf};
use std::time::Instant;

use rusqlite::Connection;
use tokio::sync::{mpsc, oneshot};

use crate::engine::store::commands::{CacheCmd, Queued};
use crate::engine::store::dispatch;
use crate::engine::store::migrate::{move_aside, use_wal};
use crate::engine::store::schema::{attach_drafts, migrate};

#[derive(Clone)]
pub struct CacheHandle {
    tx: mpsc::UnboundedSender<Queued>,
}

impl CacheHandle {
    /// Open (or create) the cache database and spawn the background thread.
    pub fn open(app_id: &str) -> Result<Self, CacheError> {
        Self::open_in(&Self::resolve_path()?, app_id)
    }

    /// `open`, with `cache-<app>.db` and `drafts-<app>.db` in `db_path`.
    pub(in crate::engine::store) fn open_in(
        db_path: &Path,
        app_id: &str,
    ) -> Result<Self, CacheError> {
        std::fs::create_dir_all(db_path)
            .map_err(|e| CacheError::Open(format!("Failed to create cache dir: {e}")))?;
        let db_file = db_path.join(format!("cache-{app_id}.db"));
        let mut conn = match Self::open_file(&db_file) {
            Ok(conn) => conn,
            // A newer app's cache, and that app may be running: leave the
            // file to it, and cache in memory this time.
            Err(e @ CacheError::NewerSchema { .. }) => {
                log::error!("{e}; leaving it for the newer app, caching in memory until restart");
                Self::open_memory()?
            }
            // Everything in it can be fetched again: keep the file, start empty.
            Err(e) if e.cache_cannot_migrate() => {
                let aside = move_aside(&db_file)?;
                log::error!(
                    "{e}; moved the cache to {} and starting fresh",
                    aside.display()
                );
                Self::open_file(&db_file)?
            }
            // Transient (a full disk, I/O, a lock): the file is intact.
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
        let mut conn = Self::open_memory()?;
        attach_drafts(&mut conn, ":memory:")?;
        Self::start(conn)
    }

    /// An in-memory cache database at the current schema.
    fn open_memory() -> Result<Connection, CacheError> {
        let mut conn =
            Connection::open_in_memory().map_err(sqlite("Failed to open in-memory cache"))?;
        Self::prepare(&mut conn)?;
        Ok(conn)
    }

    /// Pragmas, then the schema migrations.
    fn prepare(conn: &mut Connection) -> Result<(), CacheError> {
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;\
             PRAGMA foreign_keys = ON;",
        )
        .map_err(sqlite("Failed to set cache pragmas"))?;
        use_wal(conn, "main")?;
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
    pub(in crate::engine::store) async fn ask<T>(
        &self,
        command: impl FnOnce(oneshot::Sender<Result<T, CacheError>>) -> CacheCmd,
    ) -> Result<T, CacheError> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Queued {
                cmd: command(reply),
                sent: Instant::now(),
            })
            .map_err(|_| CacheError::Closed)?;
        rx.await.map_err(|_| CacheError::Closed)?
    }

    fn resolve_path() -> Result<PathBuf, CacheError> {
        let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
        Ok(base.join("neverlight-mail"))
    }
}

#[cfg(test)]
#[path = "open_tests.rs"]
mod tests;
