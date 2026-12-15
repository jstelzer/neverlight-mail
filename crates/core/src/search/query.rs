//! The search language (#222): what's typed in a search box, parsed once
//! for every client and both searches (the cache's index and the server's
//! `Email/query`).
//!
//! Words and `"quoted phrases"` match anywhere; operators narrow:
//! `from:`, `to:`, `cc:`, `subject:` (a word or a quoted phrase),
//! `in:<folder>` (its name, path or role), `in:all` (every account, not a
//! folder; with another `in:`, that folder in each account that has it),
//! `has:attachment`, `is:unread`,
//! `is:read`, `is:starred` (or `is:flagged`), `before:` and `after:` (a day,
//! `YYYY-MM-DD` or `YYYY/MM/DD`, in local time). A leading `-` excludes
//! any of them. Everything must match. An operator with a value it doesn't
//! know (`is:foo`, `before:soon`) is searched as a word, and one with no
//! value yet (`from:`, still being typed) is ignored.

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

/// A parsed search: its terms, all of which must match, and the accounts
/// it searches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    terms: Vec<Term>,
    scope: SearchScope,
}

/// Which accounts a search covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchScope {
    /// The account the search was started in.
    #[default]
    Account,
    /// Every account (`in:all`).
    AllAccounts,
}

/// One condition, and whether a message must match it or must not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Term {
    pub(crate) polarity: Polarity,
    pub(crate) kind: TermKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Polarity {
    Include,
    Exclude,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TermKind {
    /// Anywhere: subject, sender, recipients, body.
    Text(Text),
    Field(Field, Text),
    /// A folder by name, path or role, as typed; resolved against the
    /// account's folders when the search runs.
    Folder(String),
    HasAttachment,
    Keyword(Keyword),
    /// Received before the start of this (local) day.
    Before(Timestamp),
    /// Received on or after the start of this (local) day.
    After(Timestamp),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    From,
    To,
    Cc,
    Subject,
}

/// The two keywords `is:` asks about (RFC 8621 §4.1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keyword {
    Seen,
    Flagged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Text {
    pub(crate) value: String,
    pub(crate) form: TextForm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextForm {
    /// Typed bare: the cache also matches words it starts.
    Word,
    /// Typed in quotes: these words, in this order, whole.
    Phrase,
}

impl SearchQuery {
    /// Parse `input`, with days in the system's time zone.
    pub fn parse(input: &str) -> SearchQuery {
        SearchQuery::parse_in(input, &TimeZone::system())
    }

    pub(crate) fn parse_in(input: &str, tz: &TimeZone) -> SearchQuery {
        let mut scope = SearchScope::Account;
        let terms = tokens(input)
            .into_iter()
            .filter_map(|(_, token)| {
                // `in:all` is the scope, not a folder; `-in:all` excludes
                // nothing it could name, so it's a word like any value an
                // operator doesn't take.
                if token.key.as_deref() == Some("in") && token.value.eq_ignore_ascii_case("all") {
                    return match token.polarity {
                        Polarity::Include => {
                            scope = SearchScope::AllAccounts;
                            None
                        }
                        Polarity::Exclude => Some(Term {
                            polarity: Polarity::Exclude,
                            kind: TermKind::Text(Text {
                                value: format!("in:{}", token.value),
                                form: token.form,
                            }),
                        }),
                    };
                }
                term(token, tz)
            })
            .collect();
        SearchQuery { terms, scope }
    }

    /// The accounts it searches.
    pub fn scope(&self) -> SearchScope {
        self.scope
    }

    /// The accounts whose servers it asks: `active`, or under `in:all`
    /// every one of `accounts`.
    pub fn accounts<'a>(&self, active: &'a str, accounts: &[&'a str]) -> Vec<&'a str> {
        match self.scope {
            SearchScope::Account => vec![active],
            SearchScope::AllAccounts => accounts.to_vec(),
        }
    }

    /// Nothing to search for: blank, or only operators still being typed.
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    pub(crate) fn terms(&self) -> &[Term] {
        &self.terms
    }
}

/// A word typed bare where the cache matches it as text: anywhere, or in
/// `from:` `to:` `cc:` `subject:`. Not a phrase, nor an excluded word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TypedWord<'a> {
    /// Where it starts in the input, in bytes.
    pub(crate) at: usize,
    pub(crate) value: &'a str,
}

/// The words in `input` a "did you mean" could correct (#222 step 5).
pub(crate) fn typed_words(input: &str) -> Vec<TypedWord<'_>> {
    const FIELDS: [&str; 4] = ["from", "to", "cc", "subject"];
    tokens(input)
        .into_iter()
        .filter(|(_, t)| t.polarity == Polarity::Include && t.form == TextForm::Word)
        .filter(|(_, t)| t.key.as_deref().is_none_or(|key| FIELDS.contains(&key)))
        .map(|(at, t)| TypedWord { at, value: t.value })
        .collect()
}

/// A piece of the input as typed, before it means anything.
#[derive(Debug, PartialEq, Eq)]
struct Token<'a> {
    polarity: Polarity,
    /// `from` in `from:alice`; `None` for a plain word or phrase.
    key: Option<String>,
    value: &'a str,
    form: TextForm,
}

const KEYS: [&str; 9] = [
    "from", "to", "cc", "subject", "in", "has", "is", "before", "after",
];

/// The tokens of `input`, each with where its value starts (in bytes).
fn tokens(input: &str) -> Vec<(usize, Token<'_>)> {
    let mut tokens = Vec::new();
    let mut rest = input.trim_start();
    while !rest.is_empty() {
        let (polarity, body) = match rest.strip_prefix('-') {
            Some(after) if after.starts_with(|c: char| !c.is_whitespace()) => {
                (Polarity::Exclude, after)
            }
            _ => (Polarity::Include, rest),
        };
        let (token, after) = token(polarity, body);
        tokens.extend(token.map(|t| (offset(input, t.value), t)));
        rest = after.trim_start();
    }
    tokens
}

/// Where `part`, a slice of `whole`, starts in it.
fn offset(whole: &str, part: &str) -> usize {
    part.as_ptr() as usize - whole.as_ptr() as usize
}

/// The token at the start of `input`, and what follows it.
fn token(polarity: Polarity, input: &str) -> (Option<Token<'_>>, &str) {
    if let Some(quoted) = input.strip_prefix('"') {
        let (value, rest) = until_quote(quoted);
        return (text_token(polarity, None, value, TextForm::Phrase), rest);
    }
    let end = input
        .find(|c: char| c.is_whitespace() || c == '"')
        .unwrap_or(input.len());
    let (word, rest) = input.split_at(end);
    let Some((key, value)) = word.split_once(':') else {
        return (text_token(polarity, None, word, TextForm::Word), rest);
    };
    let key = key.to_lowercase();
    if !KEYS.contains(&key.as_str()) {
        return (text_token(polarity, None, word, TextForm::Word), rest);
    }
    if value.is_empty() {
        let Some(quoted) = rest.strip_prefix('"') else {
            // `from:` with nothing yet.
            return (None, rest);
        };
        let (value, rest) = until_quote(quoted);
        return (
            text_token(polarity, Some(key), value, TextForm::Phrase),
            rest,
        );
    }
    (text_token(polarity, Some(key), value, TextForm::Word), rest)
}

/// The text up to the closing quote (or the end, if it's never closed),
/// and what follows the quote.
fn until_quote(input: &str) -> (&str, &str) {
    match input.split_once('"') {
        Some((value, rest)) => (value, rest),
        None => (input, ""),
    }
}

/// A token, unless `value` has nothing to search for (blank, or only
/// punctuation, which no index holds).
fn text_token(
    polarity: Polarity,
    key: Option<String>,
    value: &str,
    form: TextForm,
) -> Option<Token<'_>> {
    let value = value.trim();
    if !value.chars().any(char::is_alphanumeric) {
        return None;
    }
    Some(Token {
        polarity,
        key,
        value,
        form,
    })
}

fn term(token: Token<'_>, tz: &TimeZone) -> Option<Term> {
    let Token {
        polarity,
        key,
        value,
        form,
    } = token;
    let Some(key) = key else {
        let kind = TermKind::Text(Text {
            value: value.to_string(),
            form,
        });
        return Some(Term { polarity, kind });
    };
    let kind = match operator(&key, value, form, tz) {
        // is:unread is "not $seen".
        Some(Operator::Unread) => {
            let kind = TermKind::Keyword(Keyword::Seen);
            return Some(Term {
                polarity: polarity.flip(),
                kind,
            });
        }
        Some(Operator::Kind(kind)) => kind,
        // A value the operator doesn't take: search for what was typed.
        None => TermKind::Text(Text {
            value: format!("{key}:{value}"),
            form,
        }),
    };
    Some(Term { polarity, kind })
}

enum Operator {
    Kind(TermKind),
    Unread,
}

fn operator(key: &str, value: &str, form: TextForm, tz: &TimeZone) -> Option<Operator> {
    let text = || Text {
        value: value.to_string(),
        form,
    };
    let lower = value.to_lowercase();
    let kind = match key {
        "from" => TermKind::Field(Field::From, text()),
        "to" => TermKind::Field(Field::To, text()),
        "cc" => TermKind::Field(Field::Cc, text()),
        "subject" => TermKind::Field(Field::Subject, text()),
        "in" => TermKind::Folder(value.to_string()),
        "has" => match lower.as_str() {
            "attachment" | "attachments" => TermKind::HasAttachment,
            _ => return None,
        },
        "is" => match lower.as_str() {
            "unread" => return Some(Operator::Unread),
            "read" => TermKind::Keyword(Keyword::Seen),
            "starred" | "flagged" => TermKind::Keyword(Keyword::Flagged),
            _ => return None,
        },
        "before" => TermKind::Before(start_of_day(value, tz)?),
        "after" => TermKind::After(start_of_day(value, tz)?),
        _ => return None,
    };
    Some(Operator::Kind(kind))
}

/// The first instant of the day `value` names, in `tz`.
fn start_of_day(value: &str, tz: &TimeZone) -> Option<Timestamp> {
    let date: Date = value.replace('/', "-").parse().ok()?;
    let zoned = date.to_zoned_datetime(tz.clone()).ok()?;
    Some(zoned.timestamp())
}

impl Polarity {
    fn flip(self) -> Polarity {
        match self {
            Polarity::Include => Polarity::Exclude,
            Polarity::Exclude => Polarity::Include,
        }
    }
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
