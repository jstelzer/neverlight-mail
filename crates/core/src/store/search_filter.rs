//! A search (#222) as a `WHERE` clause over `messages m`: the cache's side
//! of what `SearchQuery::jmap_filter` is for the server.

use rusqlite::types::Value as SqlValue;

use crate::engine::models::Folder;
use crate::engine::search::{
    Field, Keyword, Polarity, SearchError, SearchQuery, TermKind, Text, TextForm, mailbox_ids,
};

/// The conditions, ANDed, with their parameters in order (`?`).
#[derive(Debug, Default, PartialEq)]
pub(super) struct LocalFilter {
    pub(super) sql: String,
    pub(super) params: Vec<SqlValue>,
}

/// A row the full-text index matches.
const MATCHES: &str = "m.rowid IN (SELECT rowid FROM message_fts WHERE message_fts MATCH ?)";

pub(super) fn local_filter(
    query: &SearchQuery,
    folders: &[Folder],
) -> Result<LocalFilter, SearchError> {
    let mut filter = LocalFilter::default();
    for term in query.terms() {
        let (sql, params) = match &term.kind {
            TermKind::Text(text) => (MATCHES.to_string(), vec![fts(None, text)]),
            TermKind::Field(Field::From, text) => {
                (MATCHES.to_string(), vec![fts(Some("sender"), text)])
            }
            TermKind::Field(Field::Subject, text) => {
                (MATCHES.to_string(), vec![fts(Some("subject"), text)])
            }
            // Not in the index yet: a substring of the header.
            TermKind::Field(Field::To, text) => contains("m.recipient", text),
            TermKind::Field(Field::Cc, text) => contains("m.cc", text),
            TermKind::Folder(name) => {
                let ids = mailbox_ids(name, folders)?;
                let marks = vec!["?"; ids.len()].join(", ");
                let sql = format!(
                    "EXISTS (SELECT 1 FROM message_mailboxes mm
                     WHERE mm.account_id = m.account_id AND mm.email_id = m.email_id
                       AND mm.mailbox_id IN ({marks}))"
                );
                let params = ids
                    .into_iter()
                    .map(|id| SqlValue::Text(id.into()))
                    .collect();
                (sql, params)
            }
            TermKind::HasAttachment => ("m.has_attachments = 1".to_string(), vec![]),
            TermKind::Keyword(Keyword::Seen) => ("m.is_read = 1".to_string(), vec![]),
            TermKind::Keyword(Keyword::Flagged) => ("m.is_starred = 1".to_string(), vec![]),
            TermKind::Before(at) => (
                "m.timestamp < ?".to_string(),
                vec![SqlValue::Integer(at.as_second())],
            ),
            TermKind::After(at) => (
                "m.timestamp >= ?".to_string(),
                vec![SqlValue::Integer(at.as_second())],
            ),
        };
        filter.and(term.polarity, &sql, params);
    }
    Ok(filter)
}

impl LocalFilter {
    fn and(&mut self, polarity: Polarity, sql: &str, params: Vec<SqlValue>) {
        if !self.sql.is_empty() {
            self.sql.push_str(" AND ");
        }
        match polarity {
            Polarity::Include => self.sql.push_str(&format!("({sql})")),
            Polarity::Exclude => self.sql.push_str(&format!("NOT ({sql})")),
        }
        self.params.extend(params);
    }
}

/// An FTS5 query for `text`, in `column` or any. The text is always one
/// quoted string, so nothing typed is read as FTS5 syntax; a word of three
/// or more characters also matches words it starts (`inv` finds
/// "Invoice"), a phrase only itself.
fn fts(column: Option<&str>, text: &Text) -> SqlValue {
    let quoted = format!("\"{}\"", text.value.replace('"', "\"\""));
    let prefix = match text.form {
        TextForm::Word if text.value.chars().count() >= 3 => "*",
        TextForm::Word | TextForm::Phrase => "",
    };
    let query = match column {
        Some(column) => format!("{column} : {quoted}{prefix}"),
        None => format!("{quoted}{prefix}"),
    };
    SqlValue::Text(query)
}

/// `column` holds `text` anywhere (ASCII case ignored, as `LIKE` does).
fn contains(column: &str, text: &Text) -> (String, Vec<SqlValue>) {
    let escaped = text
        .value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    (
        format!("IFNULL({column}, '') LIKE ? ESCAPE '\\'"),
        vec![SqlValue::Text(format!("%{escaped}%"))],
    )
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;

    use super::*;

    fn filter(input: &str) -> LocalFilter {
        let query = SearchQuery::parse_in(input, &TimeZone::UTC);
        local_filter(&query, &[]).expect("filter")
    }

    fn text(value: &str) -> SqlValue {
        SqlValue::Text(value.into())
    }

    #[test]
    fn words_match_by_prefix_from_three_characters() {
        assert_eq!(
            filter("in inv").params,
            vec![text("\"in\""), text("\"inv\"*")]
        );
    }

    #[test]
    fn a_phrase_matches_only_itself() {
        assert_eq!(filter("\"q3 plan\"").params, vec![text("\"q3 plan\"")]);
    }

    #[test]
    fn fts_syntax_typed_is_searched_as_text() {
        assert_eq!(
            filter("a\"b OR NEAR(x)").params,
            vec![text("\"a\""), text("\"b OR NEAR(x)\"")]
        );
    }

    #[test]
    fn from_and_subject_search_their_index_columns() {
        assert_eq!(
            filter("from:alice subject:\"q3 plan\"").params,
            vec![text("sender : \"alice\"*"), text("subject : \"q3 plan\"")]
        );
    }

    #[test]
    fn to_escapes_like_wildcards() {
        assert_eq!(filter("to:a_b%c").params, vec![text("%a\\_b\\%c%")]);
    }

    #[test]
    fn an_excluded_term_is_negated() {
        let filter = filter("budget -is:starred");
        assert_eq!(
            filter.sql,
            format!("({MATCHES}) AND NOT (m.is_starred = 1)")
        );
    }
}
