//! A search (#222) as a `WHERE` clause over `messages m`: the cache's side
//! of what `SearchQuery::jmap_filter` is for the server.

use rusqlite::types::Value as SqlValue;

use crate::engine::models::Folder;
use crate::engine::search::{
    Field, Keyword, Polarity, SearchError, SearchQuery, TermKind, Text, TextForm, mailbox_ids,
};

/// A search as SQL.
#[derive(Debug, Default, PartialEq)]
pub(super) struct LocalFilter {
    /// Every included text term (words, phrases, from: to: cc: subject:) as
    /// one FTS5 query, ANDed: the rows it matches are the ones ranked
    /// (`search_index::RANK`). `None` when the search has no text to match.
    pub(super) matched: Option<String>,
    /// The other conditions, ANDed (empty for none), with their parameters
    /// in order (`?`).
    pub(super) sql: String,
    pub(super) params: Vec<SqlValue>,
}

/// A row the full-text index matches: how an excluded text term is tested.
const MATCHES: &str = "m.rowid IN (SELECT rowid FROM message_fts WHERE message_fts MATCH ?)";

/// `folders`: each account searched, with its folders. A folder `in:`
/// names counts in each account that has it, and is an error only if none
/// does; `-in:` a folder none has excludes nothing, so it's dropped (#239).
pub(super) fn local_filter(
    query: &SearchQuery,
    folders: &[(String, Vec<Folder>)],
) -> Result<LocalFilter, SearchError> {
    let mut filter = LocalFilter::default();
    let mut matched = Vec::new();
    for term in query.terms() {
        let text_query = match &term.kind {
            TermKind::Text(text) => Some(fts(None, text)),
            TermKind::Field(field, text) => Some(fts(Some(column(*field)), text)),
            _ => None,
        };
        if let Some(text_query) = text_query {
            match term.polarity {
                Polarity::Include => matched.push(text_query),
                Polarity::Exclude => {
                    filter.and(Polarity::Exclude, MATCHES, vec![SqlValue::Text(text_query)])
                }
            }
            continue;
        }
        let (sql, params) = match &term.kind {
            TermKind::Text(_) | TermKind::Field(..) => continue,
            TermKind::Folder(name) => match (in_folder(name, folders), term.polarity) {
                (Ok(found), _) => found,
                (Err(SearchError::UnknownFolder(_)), Polarity::Exclude) => continue,
                (Err(e), Polarity::Include) => return Err(e),
            },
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
    if !matched.is_empty() {
        filter.matched = Some(matched.join(" AND "));
    }
    Ok(filter)
}

/// A message in a folder named `name`, in any account searched that has one.
/// Mailbox ids are unique only within an account, so each goes with its
/// account.
fn in_folder(
    name: &str,
    folders: &[(String, Vec<Folder>)],
) -> Result<(String, Vec<SqlValue>), SearchError> {
    let mut any = Vec::new();
    let mut params = Vec::new();
    for (account_id, account_folders) in folders {
        let Ok(ids) = mailbox_ids(name, account_folders) else {
            continue;
        };
        any.push(format!(
            "(mm.account_id = ? AND mm.mailbox_id IN ({}))",
            vec!["?"; ids.len()].join(", ")
        ));
        params.push(SqlValue::Text(account_id.clone()));
        params.extend(ids.into_iter().map(|id| SqlValue::Text(id.into())));
    }
    if any.is_empty() {
        return Err(SearchError::UnknownFolder(name.to_string()));
    }
    let sql = format!(
        "EXISTS (SELECT 1 FROM message_mailboxes mm
         WHERE mm.account_id = m.account_id AND mm.email_id = m.email_id
           AND ({}))",
        any.join(" OR ")
    );
    Ok((sql, params))
}

/// The index column (`search_index`) an operator searches.
fn column(field: Field) -> &'static str {
    match field {
        Field::From => "sender",
        Field::To => "recipient",
        Field::Cc => "cc",
        Field::Subject => "subject",
    }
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
fn fts(column: Option<&str>, text: &Text) -> String {
    let quoted = format!("\"{}\"", text.value.replace('"', "\"\""));
    let prefix = match text.form {
        TextForm::Word if text.value.chars().count() >= 3 => "*",
        TextForm::Word | TextForm::Phrase => "",
    };
    match column {
        Some(column) => format!("{column} : {quoted}{prefix}"),
        None => format!("{quoted}{prefix}"),
    }
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;

    use super::*;

    fn filter(input: &str) -> LocalFilter {
        let query = SearchQuery::parse_in(input, &TimeZone::UTC);
        local_filter(&query, &[("a".into(), Vec::new())]).expect("filter")
    }

    fn matched(input: &str) -> String {
        filter(input).matched.expect("text to match")
    }

    #[test]
    fn words_match_by_prefix_from_three_characters() {
        assert_eq!(matched("in inv"), "\"in\" AND \"inv\"*");
    }

    #[test]
    fn a_phrase_matches_only_itself() {
        assert_eq!(matched("\"q3 plan\""), "\"q3 plan\"");
    }

    #[test]
    fn fts_syntax_typed_is_searched_as_text() {
        assert_eq!(matched("a\"b OR NEAR(x)"), "\"a\" AND \"b OR NEAR(x)\"");
    }

    #[test]
    fn each_operator_searches_its_index_column() {
        assert_eq!(
            matched("from:alice to:bob cc:dave subject:\"q3 plan\""),
            "sender : \"alice\"* AND recipient : \"bob\"* AND cc : \"dave\"* \
             AND subject : \"q3 plan\""
        );
    }

    #[test]
    fn without_text_nothing_is_matched() {
        let filter = filter("is:starred");
        assert_eq!(filter.matched, None);
        assert_eq!(filter.sql, "(m.is_starred = 1)");
    }

    #[test]
    fn an_excluded_term_is_negated_and_not_ranked() {
        let filter = filter("budget -from:alice -is:starred");
        assert_eq!(filter.matched.as_deref(), Some("\"budget\"*"));
        assert_eq!(
            filter.sql,
            format!("NOT ({MATCHES}) AND NOT (m.is_starred = 1)")
        );
        assert_eq!(
            filter.params,
            vec![SqlValue::Text("sender : \"alice\"*".into())]
        );
    }
}
