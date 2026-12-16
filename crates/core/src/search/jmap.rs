//! A search as the server's `Email/query` filter (RFC 8621 §4.4.1).

use serde_json::{Value, json};

use super::folder::{SearchError, mailbox_ids};
use super::query::{Field, Keyword, Polarity, SearchQuery, SearchScope, Term, TermKind, TextForm};
use crate::engine::models::Folder;

/// The `filter` of an `Email/query`: a `FilterCondition`, or a
/// `FilterOperator` over them.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchFilter(Value);

impl SearchFilter {
    pub(crate) fn json(&self) -> &Value {
        &self.0
    }
}

/// What to ask one account's server.
#[derive(Debug, Clone, PartialEq)]
pub enum AccountSearch {
    Ask(SearchFilter),
    /// Nothing: an `in:all` search is only in a folder this account
    /// doesn't have, so it has no hits.
    Skip,
}

impl SearchQuery {
    /// The query for one account's server, `folders` being its folders.
    /// Searching every account (`in:all`), an account without the folder
    /// `in:` names is skipped; searching one, that's an error. `-in:` a
    /// folder the account doesn't have excludes nothing (#239).
    pub fn account_search(&self, folders: &[Folder]) -> Result<AccountSearch, SearchError> {
        match (self.jmap_filter(folders), self.scope()) {
            (Ok(filter), _) => Ok(AccountSearch::Ask(filter)),
            (Err(SearchError::UnknownFolder(_)), SearchScope::AllAccounts) => {
                Ok(AccountSearch::Skip)
            }
            (Err(e), SearchScope::Account) => Err(e),
        }
    }

    /// The query as an `Email/query` filter: every term must match (`AND`).
    /// `in:` resolves against `folders`, the account's; a folder it doesn't
    /// name is an error rather than a search of nothing. `-in:` such a
    /// folder is dropped: none of the account's mail is in it.
    pub fn jmap_filter(&self, folders: &[Folder]) -> Result<SearchFilter, SearchError> {
        let mut conditions = Vec::new();
        for term in self.terms() {
            if let Some(condition) = condition(term, folders)? {
                conditions.push(condition);
            }
        }
        let filter = match conditions.len() {
            0 => json!({}),
            1 => conditions.remove(0),
            _ => operator("AND", conditions),
        };
        Ok(SearchFilter(filter))
    }
}

/// `term` as a condition, or `None` when it matches every message.
fn condition(term: &Term, folders: &[Folder]) -> Result<Option<Value>, SearchError> {
    let include = term.polarity == Polarity::Include;
    let positive = match &term.kind {
        // These two say "not" themselves.
        TermKind::HasAttachment => return Ok(Some(json!({ "hasAttachment": include }))),
        TermKind::Keyword(keyword) => {
            let property = if include { "hasKeyword" } else { "notKeyword" };
            return Ok(Some(json!({ property: keyword_name(*keyword) })));
        }
        // A phrase goes in quotes, as the servers' text search takes one.
        TermKind::Text(text) => match text.form {
            TextForm::Word => json!({ "text": text.value }),
            TextForm::Phrase => json!({ "text": format!("\"{}\"", text.value) }),
        },
        TermKind::Field(field, text) => json!({ field_property(*field): text.value }),
        TermKind::Folder(name) => {
            let found = match (mailbox_ids(name, folders), term.polarity) {
                (Ok(found), _) => found,
                (Err(SearchError::UnknownFolder(_)), Polarity::Exclude) => return Ok(None),
                (Err(e), Polarity::Include) => return Err(e),
            };
            let mut ids: Vec<Value> = found
                .into_iter()
                .map(|id| json!({ "inMailbox": id }))
                .collect();
            match ids.len() {
                1 => ids.remove(0),
                _ => operator("OR", ids),
            }
        }
        TermKind::Before(at) => json!({ "before": at.to_string() }),
        TermKind::After(at) => json!({ "after": at.to_string() }),
    };
    Ok(Some(match term.polarity {
        Polarity::Include => positive,
        Polarity::Exclude => operator("NOT", vec![positive]),
    }))
}

fn operator(name: &str, conditions: Vec<Value>) -> Value {
    json!({ "operator": name, "conditions": conditions })
}

fn field_property(field: Field) -> &'static str {
    match field {
        Field::From => "from",
        Field::To => "to",
        Field::Cc => "cc",
        Field::Subject => "subject",
    }
}

fn keyword_name(keyword: Keyword) -> &'static str {
    match keyword {
        Keyword::Seen => "$seen",
        Keyword::Flagged => "$flagged",
    }
}

#[cfg(test)]
#[path = "jmap_tests.rs"]
mod tests;
