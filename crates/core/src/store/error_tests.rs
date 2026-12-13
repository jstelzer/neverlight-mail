use rusqlite::ffi;

use super::CacheError;

fn step_failed(code: i32) -> CacheError {
    CacheError::Migration {
        version: 2,
        name: "a step",
        source: rusqlite::Error::SqliteFailure(ffi::Error::new(code), None),
    }
}

#[test]
fn a_step_the_schema_cant_take_sets_the_cache_aside() {
    for code in [
        ffi::SQLITE_ERROR,
        ffi::SQLITE_CONSTRAINT,
        ffi::SQLITE_CORRUPT,
        ffi::SQLITE_NOTADB,
    ] {
        assert!(step_failed(code).cache_cannot_migrate(), "code {code}");
    }
    let unreadable = CacheError::Migration {
        version: 2,
        name: "a step",
        source: rusqlite::Error::InvalidColumnName("found".into()),
    };
    assert!(unreadable.cache_cannot_migrate());
}

#[test]
fn a_transient_failure_leaves_the_cache_alone() {
    for code in [
        ffi::SQLITE_BUSY,
        ffi::SQLITE_LOCKED,
        ffi::SQLITE_FULL,
        ffi::SQLITE_IOERR,
        ffi::SQLITE_NOMEM,
        ffi::SQLITE_READONLY,
        ffi::SQLITE_CANTOPEN,
        ffi::SQLITE_INTERRUPT,
        ffi::SQLITE_PERM,
    ] {
        assert!(!step_failed(code).cache_cannot_migrate(), "code {code}");
    }
}

#[test]
fn only_a_migration_can_set_the_cache_aside() {
    assert!(
        !CacheError::NewerSchema {
            found: 10,
            known: 9
        }
        .cache_cannot_migrate()
    );
    assert!(!CacheError::Closed.cache_cannot_migrate());
}
