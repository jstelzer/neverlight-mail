//! The cache's errors (#14).

/// Why a cache command failed.
#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    /// A SQLite call failed; `context` says which.
    #[error("{context}: {source}")]
    Sqlite {
        context: &'static str,
        #[source]
        source: rusqlite::Error,
    },
    /// The cache thread is gone: it panicked, or the app is shutting down.
    #[error("Cache unavailable")]
    Closed,
    /// The cache couldn't be opened: its directory, file, schema or thread.
    #[error("{0}")]
    Open(String),
    /// A schema migration failed; the cache is left at `version - 1`.
    #[error("Cache migration {version} ({name}) failed: {source}")]
    Migration {
        version: usize,
        name: &'static str,
        #[source]
        source: rusqlite::Error,
    },
    /// The cache was written by a newer version of the app.
    #[error("Cache schema v{found} is newer than this app understands (v{known})")]
    NewerSchema { found: usize, known: usize },
    /// Stored data, or a request, that the cache can't make sense of.
    #[error("{0}")]
    Invalid(String),
    /// A search that can't run as typed (#222): `in:` named no folder.
    #[error(transparent)]
    Search(#[from] crate::engine::search::SearchError),
}

impl CacheError {
    /// A migration step this cache file can never take: its schema isn't
    /// what the step expects, or the file is damaged. Retrying won't help,
    /// so the cache is set aside and started fresh.
    ///
    /// Anything else, a full disk, an I/O error, a lock held too long, rolls
    /// the step back and leaves the file intact: the open fails, and the
    /// next one tries again. Setting the cache aside for those would throw
    /// away a good cache.
    pub(crate) fn cache_cannot_migrate(&self) -> bool {
        let CacheError::Migration { source, .. } = self else {
            return false;
        };
        let rusqlite::Error::SqliteFailure(failure, _) = source else {
            // Reading a row the step expected; the schema isn't what it
            // should be.
            return true;
        };
        use rusqlite::ErrorCode as Code;
        !matches!(
            failure.code,
            Code::DatabaseBusy
                | Code::DatabaseLocked
                | Code::OutOfMemory
                | Code::ReadOnly
                | Code::OperationInterrupted
                | Code::SystemIoFailure
                | Code::DiskFull
                | Code::CannotOpen
                | Code::FileLockingProtocolFailed
                | Code::NoLargeFileSupport
                | Code::PermissionDenied
        )
    }
}

/// `map_err` for a SQLite call: `.map_err(sqlite("Cache tx error"))`.
pub(crate) fn sqlite(context: &'static str) -> impl FnOnce(rusqlite::Error) -> CacheError {
    move |source| CacheError::Sqlite { context, source }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
