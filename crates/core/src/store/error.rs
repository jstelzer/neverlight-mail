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
}

/// `map_err` for a SQLite call: `.map_err(sqlite("Cache tx error"))`.
pub(crate) fn sqlite(context: &'static str) -> impl FnOnce(rusqlite::Error) -> CacheError {
    move |source| CacheError::Sqlite { context, source }
}
