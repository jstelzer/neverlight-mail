//! The server's search (#222 step 3): one hit per thread, a page at a time,
//! with what matched.
//!
//! One request holds `Email/query` (the search's filter, `collapseThreads`:
//! a thread's best email stands for it, as in the thread list), `Email/get`
//! of those emails and `SearchSnippet/get` (RFC 8621 §5.1) for them. A server
//! that refuses the snippets (a method error fails the whole request) is
//! asked again without them: its hits come with none.
//!
//! Pages go by `receivedAt`, as the thread list's do (`thread_page.rs`):
//! the next page asks from the last hit's second, inclusive, and drops the
//! hits it already gave at that second. Positions would skip mail that's
//! archived between pages.

use serde_json::{Value, json};

use super::query::{SUMMARY_PROPERTIES, parse_email_list, parse_query_result};
use super::thread_page::format_utc_date;
use crate::engine::client::{JmapClient, JmapError, JmapResponse};
use crate::engine::error::response;
use crate::engine::models::MessageSummary;
use crate::engine::search::{SearchFilter, SearchOrder};

/// Where a page of hits starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchFrom {
    /// The first page, in this order. The server can't rank by relevance
    /// (RFC 8621 §4.4.2 sorts by properties), so `Relevance` is newest
    /// first here.
    Start(SearchOrder),
    /// The page after the one that gave this cursor.
    After(SearchCursor),
}

/// Where the next page starts: the last hit's second, and the hits already
/// given at that second.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchCursor {
    direction: Direction,
    at: i64,
    seen: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    NewestFirst,
    OldestFirst,
}

/// One page of the server's hits.
#[derive(Debug, Clone)]
pub struct SearchPage {
    pub hits: Vec<SearchHit>,
    /// How many hits there are in all (threads, as the results are
    /// collapsed), if the server said; some don't.
    pub total: Option<u32>,
    /// Where the next page starts; `None` on the last.
    pub next: Option<SearchFrom>,
}

/// A thread the search found: the email that stands for it, and what
/// matched in it.
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub email: MessageSummary,
    /// `None` when the server gave no snippet for it, or none at all.
    pub snippet: Option<Snippet>,
}

/// Where the search matched (RFC 8621 §5): the subject and a stretch of the
/// body, each `None` when nothing in it matched.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snippet {
    pub subject: Option<Vec<SnippetPart>>,
    pub preview: Option<Vec<SnippetPart>>,
}

/// A run of snippet text. The server marks matches up in HTML; here it's
/// plain text, entities decoded, never markup to render.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnippetPart {
    Text(String),
    Match(String),
}

/// A page of threads `filter` finds, at most `limit`.
pub async fn search(
    client: &JmapClient,
    filter: &SearchFilter,
    from: &SearchFrom,
    limit: u32,
) -> Result<SearchPage, JmapError> {
    let (direction, page_filter, previous) = match from {
        SearchFrom::Start(order) => (Direction::of(*order), filter.json().clone(), None),
        SearchFrom::After(cursor) => (
            cursor.direction,
            cursor.direction.since(filter.json(), cursor.at),
            Some(cursor),
        ),
    };
    let seen = previous.map_or(&[][..], |c| &c.seen[..]);
    // Asking for the hits already seen too keeps a page full after they're
    // dropped.
    let asked = limit.saturating_add(u32::try_from(seen.len()).unwrap_or(u32::MAX));
    let calls = |snippets: Snippets| {
        let mut calls = vec![
            client.method(
                "Email/query",
                json!({
                    "filter": page_filter,
                    "sort": [{ "property": "receivedAt", "isAscending": direction.ascending() }],
                    "collapseThreads": true,
                    "position": 0,
                    "limit": asked,
                    "calculateTotal": true,
                }),
                "sq0",
            ),
            client.method(
                "Email/get",
                json!({
                    "#ids": JmapClient::result_ref("sq0", "Email/query", "/ids"),
                    "properties": SUMMARY_PROPERTIES,
                }),
                "sg0",
            ),
        ];
        if let Snippets::Asked = snippets {
            calls.push(client.method(
                "SearchSnippet/get",
                json!({
                    "filter": page_filter,
                    "#emailIds": JmapClient::result_ref("sq0", "Email/query", "/ids"),
                }),
                SNIPPETS,
            ));
        }
        calls
    };

    let resp = match client.call(calls(Snippets::Asked)).await {
        Err(JmapError::Method { method, kind, .. }) if method == SNIPPETS => {
            log::info!(
                "The server refused SearchSnippet/get ({kind:?}); searching without snippets"
            );
            client.call(calls(Snippets::Not)).await?
        }
        other => other?,
    };
    parse_page(&resp, direction, previous, asked, limit)
}

/// The snippet call's id: a method error naming it is the snippets refused.
const SNIPPETS: &str = "sn0";

#[derive(Clone, Copy)]
enum Snippets {
    Asked,
    Not,
}

impl Direction {
    fn of(order: SearchOrder) -> Direction {
        match order {
            SearchOrder::Oldest => Direction::OldestFirst,
            SearchOrder::Newest | SearchOrder::Relevance => Direction::NewestFirst,
        }
    }

    fn ascending(self) -> bool {
        match self {
            Direction::NewestFirst => false,
            Direction::OldestFirst => true,
        }
    }

    /// `filter`, from second `at` on, that second included.
    fn since(self, filter: &Value, at: i64) -> Value {
        let bound = match self {
            // `before` excludes its time; a second later keeps `at`'s.
            Direction::NewestFirst => json!({ "before": format_utc_date(at + 1) }),
            // `after` includes its time.
            Direction::OldestFirst => json!({ "after": format_utc_date(at) }),
        };
        json!({ "operator": "AND", "conditions": [filter, bound] })
    }
}

fn parse_page(
    resp: &JmapResponse,
    direction: Direction,
    previous: Option<&SearchCursor>,
    asked: u32,
    limit: u32,
) -> Result<SearchPage, JmapError> {
    let seen = previous.map_or(&[][..], |c| &c.seen[..]);
    let query = parse_query_result(response(resp, "sq0", "Email/query")?)?;
    let mut emails: std::collections::HashMap<String, MessageSummary> =
        parse_email_list(response(resp, "sg0", "Email/get")?)?
            .into_iter()
            .map(|m| (m.email_id.clone(), m))
            .collect();
    let mut snippets = match response(resp, SNIPPETS, "SearchSnippet/get") {
        Ok(found) => parse_snippets(found),
        Err(_) => std::collections::HashMap::new(),
    };

    let full = query.ids.len() >= asked as usize;
    // In the query's order; an id Email/get didn't return was removed
    // between the two.
    let hits: Vec<SearchHit> = query
        .ids
        .iter()
        .filter(|id| !seen.contains(id))
        .filter_map(|id| {
            let email = emails.remove(id)?;
            let snippet = snippets.remove(id);
            Some(SearchHit { email, snippet })
        })
        .take(limit as usize)
        .collect();

    let next = match hits.last() {
        Some(last) if full => {
            let at = last.email.timestamp;
            // The hits given at that second: this page's, and the earlier
            // pages' when this one ends on the second they did.
            let mut at_second: Vec<String> = match previous {
                Some(cursor) if cursor.at == at => cursor.seen.clone(),
                _ => Vec::new(),
            };
            at_second.extend(
                hits.iter()
                    .filter(|h| h.email.timestamp == at)
                    .map(|h| h.email.email_id.clone()),
            );
            Some(SearchFrom::After(SearchCursor {
                direction,
                at,
                seen: at_second,
            }))
        }
        // A full page that gave nothing new can't move on.
        _ => None,
    };
    Ok(SearchPage {
        hits,
        total: query.total,
        next,
    })
}

/// `SearchSnippet/get`'s list by email id. A snippet with neither part is
/// left out.
fn parse_snippets(found: &Value) -> std::collections::HashMap<String, Snippet> {
    found
        .get("list")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = item.get("emailId")?.as_str()?.to_string();
            let part = |name: &str| item.get(name).and_then(Value::as_str).map(snippet_parts);
            let snippet = Snippet {
                subject: part("subject"),
                preview: part("preview"),
            };
            (snippet != Snippet::default()).then_some((id, snippet))
        })
        .collect()
}

/// A snippet's HTML (text, entities, `<mark>` around matches) as parts.
/// Any other tag is dropped; nothing in it is ever markup.
pub(crate) fn snippet_parts(html: &str) -> Vec<SnippetPart> {
    let mut parts = Vec::new();
    let mut in_match = false;
    let mut rest = html;
    loop {
        let (text, after) = match rest.find('<') {
            Some(i) => (&rest[..i], Some(&rest[i..])),
            None => (rest, None),
        };
        push_part(&mut parts, in_match, decode_entities(text));
        let Some(tag_start) = after else {
            return parts;
        };
        let Some(end) = tag_start.find('>') else {
            // A `<` that opens no tag is text (the server should have
            // escaped it).
            push_part(&mut parts, in_match, decode_entities(tag_start));
            return parts;
        };
        match tag_start[1..end].trim().to_ascii_lowercase().as_str() {
            "mark" => in_match = true,
            "/mark" => in_match = false,
            _ => {}
        }
        rest = &tag_start[end + 1..];
    }
}

/// Add `text` as a match or not, joined to the part before when it's the
/// same kind.
fn push_part(parts: &mut Vec<SnippetPart>, in_match: bool, text: String) {
    if text.is_empty() {
        return;
    }
    match (parts.last_mut(), in_match) {
        (Some(SnippetPart::Match(prev)), true) | (Some(SnippetPart::Text(prev)), false) => {
            prev.push_str(&text);
        }
        (_, true) => parts.push(SnippetPart::Match(text)),
        (_, false) => parts.push(SnippetPart::Text(text)),
    }
}

/// `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;` and numeric references; any
/// other `&` stays as it is.
fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let decoded = rest.find(';').and_then(|end| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => name
                    .strip_prefix("#x")
                    .or_else(|| name.strip_prefix("#X"))
                    .map(|hex| u32::from_str_radix(hex, 16))
                    .or_else(|| name.strip_prefix('#').map(str::parse::<u32>))
                    .and_then(Result::ok)
                    .and_then(char::from_u32),
            }?;
            Some((c, end))
        });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
