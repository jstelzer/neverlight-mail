//! Search (#222) for Swift: core's `search::Results`, behind a lock so each
//! server's task merges into it, and the calls that feed it (the cache's
//! search and suggestion, core `email::search_account`).

use super::error::guarded;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard};

use neverlight_mail_core::email::{self, SearchFrom, Snippet, SnippetPart};
use neverlight_mail_core::models::MessageSummary;
use neverlight_mail_core::policy::Response;
use neverlight_mail_core::search::{
    Found, Results, SearchOrder, SearchQuery, SearchRow, ServerStatus,
};

use super::declarations::{
    FfiFound, FfiResponse, FfiSearchOrder, FfiSearchRow, FfiServerState, FfiSnippetKind,
    FfiSnippetPart,
};
use super::ffi::FfiError;
use super::policy::ffi_response;
use super::types::{FfiJmapSession, FfiMessageList};

/// Hits asked of a server at a time.
const PAGE: u32 = 50;

/// One search: shared by every handle on it.
pub struct FfiSearch {
    shared: Arc<Mutex<Search>>,
}

struct Search {
    query: SearchQuery,
    order: SearchOrder,
    /// The account it was started in.
    account_id: String,
    results: Results,
    suggestion: Option<String>,
    /// Accounts with a page out, so a second ask waits for it.
    out: HashSet<String>,
}

impl FfiJmapSession {
    pub async fn search_cache(
        &self,
        query: String,
        order: FfiSearchOrder,
    ) -> Result<FfiSearch, FfiError> {
        guarded(async move {
            let order = core_order(order);
            let cache = self.cache()?;
            let found = cache
                .search(self.account_id.clone(), query.clone(), order)
                .await?;
            let suggestion = match found.is_empty() {
                true => cache
                    .suggest(self.account_id.clone(), query.clone())
                    .await?
                    .map(|s| s.query),
                false => None,
            };
            Ok(FfiSearch::new(
                SearchQuery::parse(&query),
                order,
                self.account_id.clone(),
                Results::new(order, found),
                suggestion,
            ))
        })
        .await
    }

    pub async fn search_server(&self, search: FfiSearch) -> Result<FfiServerState, FfiError> {
        guarded(async move {
            let (query, from) = {
                let mut s = search.lock();
                if !s.out.insert(self.account_id.clone()) {
                    return Ok(server_state(&s.results));
                }
                let from = s
                    .results
                    .more()
                    .into_iter()
                    .find(|(account, _)| *account == self.account_id)
                    .map(|(_, from)| from)
                    .unwrap_or(SearchFrom::Start(s.order));
                s.results.asking(&self.account_id);
                (s.query.clone(), from)
            };
            let answer = email::search_account(
                Some(&self.client),
                self.cache()?,
                &self.account_id,
                &[],
                &query,
                &from,
                PAGE,
            )
            .await;
            let mut s = search.lock();
            s.out.remove(&self.account_id);
            match answer {
                Ok(page) => s.results.server_page(&self.account_id, page),
                Err(failure) => s.results.server_failed(&self.account_id, failure.recovery),
            }
            Ok(server_state(&s.results))
        })
        .await
    }
}

impl FfiSearch {
    pub(super) fn new(
        query: SearchQuery,
        order: SearchOrder,
        account_id: String,
        results: Results,
        suggestion: Option<String>,
    ) -> FfiSearch {
        let search = Search {
            query,
            order,
            account_id,
            results,
            suggestion,
            out: HashSet::new(),
        };
        FfiSearch {
            shared: Arc::new(Mutex::new(search)),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Search> {
        // A panic while holding it leaves rows that are still rows.
        self.shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn handle(&self) -> FfiSearch {
        FfiSearch {
            shared: Arc::clone(&self.shared),
        }
    }

    pub fn accounts_to_ask(&self, accounts: Vec<String>) -> Vec<String> {
        let s = self.lock();
        let every: Vec<&str> = accounts.iter().map(String::as_str).collect();
        s.query
            .accounts(&s.account_id, &every)
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    pub fn more_accounts(&self) -> Vec<String> {
        self.lock()
            .results
            .more()
            .into_iter()
            .map(|(account, _)| account)
            .collect()
    }

    pub fn suggestion(&self) -> String {
        self.lock().suggestion.clone().unwrap_or_default()
    }

    pub fn server_state(&self) -> FfiServerState {
        server_state(&self.lock().results)
    }

    fn failures(&self) -> Vec<(String, Response)> {
        match self.lock().results.server_status() {
            ServerStatus::Answered { failed, .. } => failed,
            ServerStatus::NotAsked | ServerStatus::Asking => Vec::new(),
        }
    }

    pub fn failure_count(&self) -> usize {
        self.failures().len()
    }

    pub fn failure_account_at(&self, index: usize) -> String {
        self.failures()
            .into_iter()
            .nth(index)
            .map(|(account, _)| account)
            .unwrap_or_default()
    }

    pub fn failure_response_at(&self, index: usize) -> FfiResponse {
        let response = self.failures().into_iter().nth(index).map(|(_, r)| r);
        ffi_response(response.unwrap_or(Response::Report))
    }

    pub fn rows(&self) -> FfiSearchRows {
        FfiSearchRows {
            rows: self.lock().results.rows().cloned().collect(),
        }
    }
}

/// A search's rows at one moment.
pub struct FfiSearchRows {
    rows: Vec<SearchRow>,
}

impl FfiSearchRows {
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn emails(&self) -> FfiMessageList {
        let emails: Vec<MessageSummary> = self.rows.iter().map(|r| r.email.clone()).collect();
        FfiMessageList::new(emails, String::new())
    }

    pub fn row_at(&self, index: usize) -> Option<FfiSearchRow> {
        let row = self.rows.get(index)?;
        Some(FfiSearchRow {
            found: match row.found {
                Found::Cache => FfiFound::Cache,
                Found::Server => FfiFound::Server,
                Found::Both => FfiFound::Both,
            },
            subject_parts: parts(row, |s| &s.subject).len(),
            preview_parts: parts(row, |s| &s.preview).len(),
        })
    }

    pub fn subject_part_at(&self, index: usize, part: usize) -> Option<FfiSnippetPart> {
        part_at(parts(self.rows.get(index)?, |s| &s.subject), part)
    }

    pub fn preview_part_at(&self, index: usize, part: usize) -> Option<FfiSnippetPart> {
        part_at(parts(self.rows.get(index)?, |s| &s.preview), part)
    }
}

/// One of a row's snippets, as parts; none if it has none.
fn parts(row: &SearchRow, which: fn(&Snippet) -> &Option<Vec<SnippetPart>>) -> &[SnippetPart] {
    row.snippet
        .as_ref()
        .and_then(|s| which(s).as_deref())
        .unwrap_or(&[])
}

fn part_at(parts: &[SnippetPart], part: usize) -> Option<FfiSnippetPart> {
    Some(match parts.get(part)? {
        SnippetPart::Text(text) => FfiSnippetPart {
            text: text.clone(),
            kind: FfiSnippetKind::Text,
        },
        SnippetPart::Match(text) => FfiSnippetPart {
            text: text.clone(),
            kind: FfiSnippetKind::Match,
        },
    })
}

fn server_state(results: &Results) -> FfiServerState {
    match results.server_status() {
        ServerStatus::NotAsked => FfiServerState::NotAsked,
        ServerStatus::Asking => FfiServerState::Asking,
        ServerStatus::Answered { .. } => FfiServerState::Answered,
    }
}

fn core_order(order: FfiSearchOrder) -> SearchOrder {
    match order {
        FfiSearchOrder::Newest => SearchOrder::Newest,
        FfiSearchOrder::Oldest => SearchOrder::Oldest,
        FfiSearchOrder::Relevance => SearchOrder::Relevance,
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
