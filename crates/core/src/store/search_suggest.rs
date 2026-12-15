//! The cache's "did you mean" (#222 step 5): for each word typed that no
//! indexed word starts with, the closest indexed word (`search::suggest`
//! decides which), offered only if the corrected search finds something.
//!
//! The indexed words come from `fts5vocab` over `message_fts`, each with the
//! number of messages holding it. Most misspellings keep the first letter,
//! so the words sharing it are tried first (a range of the vocabulary: 2-3 ms
//! with 135,000 words, measured); only if none is close enough is every
//! word read (57 ms). A typed word is folded by a scratch FTS5
//! table with the index's own tokenizer, so it's compared as the index
//! holds it: lower case, accents folded.

use rusqlite::{Connection, params};

use super::error::{CacheError, sqlite};
use super::search_index::TOKENIZE;
use super::search_queries::do_search;
use crate::engine::search::{
    Correction, SearchOrder, Suggestion, closest, max_distance, rewrite, typed_words,
};

/// Sorts after any character a word holds, to end a range of the vocabulary.
const LAST: char = '\u{10FFFF}';

/// A search like `input` that finds something in the account, if its words
/// that find nothing are close to ones that do.
pub(super) fn do_suggest(
    conn: &Connection,
    account_id: &str,
    input: &str,
) -> Result<Option<Suggestion>, CacheError> {
    scratch_tables(conn)?;
    let mut found = Vec::new();
    for word in typed_words(input) {
        let Some(folded) = fold(conn, word.value)? else {
            continue;
        };
        let Some(max) = max_distance(folded.chars().count()) else {
            continue;
        };
        if indexed(conn, &folded)? {
            continue;
        }
        let Some(suggested) = closest_indexed(conn, &folded, max)? else {
            continue;
        };
        found.push((word.at, word.value, suggested));
    }
    if found.is_empty() {
        return Ok(None);
    }
    let edits: Vec<(usize, &str, &str)> = found
        .iter()
        .map(|(at, typed, suggested)| (*at, *typed, suggested.as_str()))
        .collect();
    let query = rewrite(input, &edits);
    if do_search(conn, account_id, &query, SearchOrder::Newest)?.is_empty() {
        return Ok(None);
    }
    let corrected = found
        .into_iter()
        .map(|(_, typed, suggested)| Correction {
            typed: typed.to_string(),
            suggested,
        })
        .collect();
    Ok(Some(Suggestion { query, corrected }))
}

/// This connection's vocabulary of the index, and the table that folds a
/// typed word (temp: nothing is written to the cache).
fn scratch_tables(conn: &Connection) -> Result<(), CacheError> {
    conn.execute_batch(&format!(
        "CREATE VIRTUAL TABLE IF NOT EXISTS temp.message_vocab
             USING fts5vocab(main, message_fts, row);
         CREATE VIRTUAL TABLE IF NOT EXISTS temp.suggest_fold
             USING fts5(word, tokenize = '{TOKENIZE}');
         CREATE VIRTUAL TABLE IF NOT EXISTS temp.suggest_fold_vocab
             USING fts5vocab(temp, suggest_fold, row);"
    ))
    .map_err(sqlite("Suggest tables error"))
}

/// `word` as the index would hold it, if it's one word there (`e-mail` is
/// two, and isn't corrected).
fn fold(conn: &Connection, word: &str) -> Result<Option<String>, CacheError> {
    conn.execute("DELETE FROM temp.suggest_fold", [])
        .map_err(sqlite("Suggest fold error"))?;
    conn.execute("INSERT INTO temp.suggest_fold (word) VALUES (?1)", [word])
        .map_err(sqlite("Suggest fold error"))?;
    let mut stmt = conn
        .prepare("SELECT term FROM temp.suggest_fold_vocab")
        .map_err(sqlite("Suggest fold error"))?;
    let terms = stmt
        .query_map([], |row| row.get::<_, String>("term"))
        .map_err(sqlite("Suggest fold error"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sqlite("Suggest fold error"))?;
    match <[String; 1]>::try_from(terms) {
        Ok([term]) => Ok(Some(term)),
        Err(_) => Ok(None),
    }
}

/// Some indexed word starts with `folded`, so the search's prefix match
/// finds it.
fn indexed(conn: &Connection, folded: &str) -> Result<bool, CacheError> {
    let mut stmt = conn
        .prepare(
            "SELECT EXISTS (SELECT 1 FROM temp.message_vocab
             WHERE term >= ?1 AND term < ?2) AS found",
        )
        .map_err(sqlite("Suggest lookup error"))?;
    stmt.query_row(params![folded, format!("{folded}{LAST}")], |row| {
        row.get("found")
    })
    .map_err(sqlite("Suggest lookup error"))
}

/// The indexed word closest to `folded`: among those with its first letter,
/// else among all.
fn closest_indexed(
    conn: &Connection,
    folded: &str,
    max: usize,
) -> Result<Option<String>, CacheError> {
    let chars = folded.chars().count();
    let first: String = folded.chars().take(1).collect();
    let same_start = words(
        conn,
        "SELECT term, doc FROM temp.message_vocab WHERE term >= ?1 AND term < ?2",
        params![first, format!("{first}{LAST}")],
        chars,
        max,
    )?;
    if let Some(word) = closest(folded, max, same_start) {
        return Ok(Some(word));
    }
    let all = words(
        conn,
        "SELECT term, doc FROM temp.message_vocab",
        params![],
        chars,
        max,
    )?;
    Ok(closest(folded, max, all))
}

/// The words `sql` reads, with their message counts, that are within `max`
/// characters of `chars` long.
fn words(
    conn: &Connection,
    sql: &str,
    params: &[&dyn rusqlite::ToSql],
    chars: usize,
    max: usize,
) -> Result<Vec<(String, i64)>, CacheError> {
    let mut stmt = conn.prepare(sql).map_err(sqlite("Suggest words error"))?;
    let mut rows = stmt.query(params).map_err(sqlite("Suggest words error"))?;
    let mut words = Vec::new();
    while let Some(row) = rows.next().map_err(sqlite("Suggest words error"))? {
        let term: String = row.get("term").map_err(sqlite("Suggest words error"))?;
        if term.chars().count().abs_diff(chars) > max {
            continue;
        }
        let docs: i64 = row.get("doc").map_err(sqlite("Suggest words error"))?;
        words.push((term, docs));
    }
    Ok(words)
}

#[cfg(test)]
#[path = "search_suggest_tests.rs"]
mod tests;
