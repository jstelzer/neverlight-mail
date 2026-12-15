//! Search (#222): the cache's hits as the query is typed, then on Enter each
//! server's, merged by core's `search::Results` into one row per thread.
//!
//! - `/` types a search (the last one's words kept to refine), Enter asks
//!   the servers, Esc goes back to the folder.
//! - Typing, a query the cache finds nothing for gets core's "did you
//!   mean" on the status line; Tab takes it.
//! - On the results, `o` changes the order (newest, oldest, relevance) and
//!   searches again; the last row asks the servers for their next page.
//! - `in:all` searches every account: each one's server, and the rows of
//!   another account carry its label.

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::email::{self, SearchFrom, SearchPage};
use neverlight_mail_core::error::{Failure, Recovery};
use neverlight_mail_core::models::{Folder, MessageSummary, ThreadSummary};
use neverlight_mail_core::policy::Response;
use neverlight_mail_core::search::{
    AccountSearch, Results, SearchOrder, SearchQuery, SearchScope, ServerStatus, Suggestion,
};
use neverlight_mail_core::store::CacheHandle;
use tokio::task::JoinSet;

use super::{App, BgResult, Lane, ListEnd, Phase};

/// Hits asked of a server at a time.
const PAGE: u32 = 50;

/// The search being typed or looked at.
pub struct SearchState {
    pub query: String,
    pub mode: SearchMode,
    pub order: SearchOrder,
    /// The merged rows, once the cache has answered the current query.
    pub results: Option<Results>,
    /// "Did you mean", while the cache finds nothing.
    pub suggestion: Option<Suggestion>,
    /// The accounts whose servers this query asks (after Enter).
    asked: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    /// The query line has the keys.
    Typing,
    /// The results are the list.
    Browsing,
}

pub enum SearchResult {
    Cache {
        lane_epoch: u64,
        result: Result<(Vec<MessageSummary>, Option<Suggestion>), String>,
    },
    Server {
        lane_epoch: u64,
        account_id: String,
        result: Result<SearchPage, Failure>,
    },
}

/// One account's server, as a search task needs it.
struct Asking {
    account_id: String,
    client: Option<JmapClient>,
    /// Its folders, if loaded; else the task reads the cache's.
    folders: Vec<Folder>,
    from: SearchFrom,
}

impl App {
    /// `/`: type a search, the current one's words kept.
    pub(super) fn start_search(&mut self) {
        match &mut self.search {
            Some(search) => search.mode = SearchMode::Typing,
            None => {
                self.search = Some(SearchState {
                    query: String::new(),
                    mode: SearchMode::Typing,
                    order: SearchOrder::default(),
                    results: None,
                    suggestion: None,
                    asked: Vec::new(),
                });
            }
        }
    }

    /// The query changed: the cache's hits for it, at once.
    pub(super) fn search_typed(&mut self) {
        self.run_search(Servers::Skip);
    }

    /// Enter: the cache's hits, then each server's.
    pub(super) fn submit_search(&mut self) {
        let Some(search) = &mut self.search else {
            return;
        };
        if SearchQuery::parse(&search.query).is_empty() {
            self.exit_search();
            return;
        }
        search.mode = SearchMode::Browsing;
        self.run_search(Servers::Ask);
    }

    /// Tab: take the suggestion.
    pub(super) fn take_suggestion(&mut self) {
        let Some(search) = &mut self.search else {
            return;
        };
        let Some(suggestion) = search.suggestion.take() else {
            return;
        };
        search.query = suggestion.query;
        self.search_typed();
    }

    /// `o` on the results: the next order, searched again.
    pub(super) fn next_search_order(&mut self) {
        let Some(search) = &mut self.search else {
            return;
        };
        search.order = next_order(search.order);
        self.run_search(Servers::Ask);
    }

    pub(super) fn exit_search(&mut self) {
        self.leave_search();
        self.status.clear();
        // Reload current folder (the rows are search hits, not its threads)
        self.threads.clear();
        self.close_conversation();
        self.spawn_load_threads();
    }

    /// Drop the search, for the folder or account the user moved to.
    pub(super) fn leave_search(&mut self) {
        self.cancel_lane(Lane::Search);
        self.search = None;
    }

    fn run_search(&mut self, servers: Servers) {
        let Some(search) = &self.search else {
            return;
        };
        let query = search.query.clone();
        let order = search.order;
        let parsed = SearchQuery::parse(&query);
        let asking = match servers {
            Servers::Skip => Vec::new(),
            Servers::Ask => self.servers_for(&parsed, &SearchFrom::Start(order)),
        };
        let asked = asking.iter().map(|a| a.account_id.clone()).collect();
        if let Some(search) = &mut self.search {
            search.asked = asked;
        }
        let lane_epoch = self.start_lane(Lane::Search);
        if parsed.is_empty() {
            if let Some(search) = &mut self.search {
                search.results = None;
                search.suggestion = None;
            }
            self.threads.clear();
            return;
        }
        self.phase = Phase::Searching;
        let account_id = self.active_account_id();
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        let handle = tokio::spawn(async move {
            let result = cache
                .search(account_id.clone(), query.clone(), order)
                .await
                .map_err(|e| e.to_string());
            let result = match result {
                Ok(found) if found.is_empty() => {
                    let suggestion = cache.suggest(account_id, query.clone()).await;
                    Ok((found, suggestion.ok().flatten()))
                }
                Ok(found) => Ok((found, None)),
                Err(e) => Err(e),
            };
            let _ = tx.send(BgResult::Search(SearchResult::Cache { lane_epoch, result }));
            ask_servers(&cache, &tx, lane_epoch, &parsed, asking).await;
        });
        self.register_lane_task(Lane::Search, handle);
    }

    /// The last row reached: each server's next page.
    pub(super) fn search_more(&mut self) {
        let Some(search) = &mut self.search else {
            return;
        };
        let Some(results) = &mut search.results else {
            return;
        };
        if !matches!(
            results.server_status(),
            ServerStatus::Answered { more: true, .. }
        ) {
            return;
        }
        let more = results.more();
        for (account_id, _) in &more {
            results.asking(account_id);
        }
        let parsed = SearchQuery::parse(&search.query);
        let asking: Vec<Asking> = more
            .into_iter()
            .filter_map(|(account_id, from)| self.asking(account_id, from))
            .collect();
        self.list_end = ListEnd::LoadingMore;
        let lane_epoch = self.start_lane(Lane::Search);
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        let handle = tokio::spawn(async move {
            ask_servers(&cache, &tx, lane_epoch, &parsed, asking).await;
        });
        self.register_lane_task(Lane::Search, handle);
    }

    /// The servers `query` asks: the active account's, or under `in:all`
    /// every account's.
    fn servers_for(&self, query: &SearchQuery, from: &SearchFrom) -> Vec<Asking> {
        let accounts: Vec<String> = match query.scope() {
            SearchScope::Account => vec![self.active_account_id()],
            SearchScope::AllAccounts => self.accounts.iter().map(|a| a.config.id.clone()).collect(),
        };
        accounts
            .into_iter()
            .filter_map(|id| self.asking(id, from.clone()))
            .collect()
    }

    fn asking(&self, account_id: String, from: SearchFrom) -> Option<Asking> {
        let account = &self.accounts[self.account_idx_by_id(&account_id)?];
        Some(Asking {
            client: account.client.clone(),
            folders: account.folders.clone(),
            account_id,
            from,
        })
    }

    pub(super) fn apply_search(&mut self, result: SearchResult) {
        let epoch = match &result {
            SearchResult::Cache { lane_epoch, .. } | SearchResult::Server { lane_epoch, .. } => {
                *lane_epoch
            }
        };
        if epoch != self.lane_epoch(Lane::Search) {
            return;
        }
        let Some(search) = &mut self.search else {
            return;
        };
        match result {
            SearchResult::Cache { result, .. } => match result {
                Ok((found, suggestion)) => {
                    let mut results = Results::new(search.order, found);
                    for account_id in &search.asked {
                        results.asking(account_id);
                    }
                    search.results = Some(results);
                    search.suggestion = suggestion;
                }
                Err(e) => {
                    self.phase = Phase::Error;
                    self.status = format!("Search error: {e}");
                    return;
                }
            },
            SearchResult::Server {
                account_id, result, ..
            } => {
                let Some(results) = &mut search.results else {
                    return;
                };
                match result {
                    Ok(page) => results.server_page(&account_id, page),
                    Err(failure) => results.server_failed(&account_id, failure.recovery),
                }
            }
        }
        self.show_search_rows();
    }

    /// The list as the results stand, the selected thread kept selected.
    fn show_search_rows(&mut self) {
        let Some(search) = &self.search else {
            return;
        };
        let Some(results) = &search.results else {
            return;
        };
        let kept = self
            .selected()
            .map(|t| (t.account_id.clone(), t.thread_id.clone()));
        self.threads = results
            .rows()
            .map(|row| ThreadSummary::single(row.email.clone()))
            .collect();
        self.selected_thread = kept
            .and_then(|(account, thread)| {
                self.threads
                    .iter()
                    .position(|t| t.account_id == account && t.thread_id == thread)
            })
            .unwrap_or(0);
        let status = results.server_status();
        self.list_end = ListEnd::End;
        self.phase = match status {
            ServerStatus::Asking => Phase::Searching,
            ServerStatus::NotAsked | ServerStatus::Answered { .. } => Phase::Idle,
        };
        self.status = summary(self.threads.len(), &status, |id| self.account_label(id));
    }

    pub(crate) fn account_label(&self, account_id: &str) -> String {
        self.account_idx_by_id(account_id)
            .map(|i| self.accounts[i].config.label.clone())
            .unwrap_or_else(|| account_id.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Servers {
    Skip,
    Ask,
}

/// Each server's answer, as it comes.
async fn ask_servers(
    cache: &CacheHandle,
    tx: &tokio::sync::mpsc::UnboundedSender<BgResult>,
    lane_epoch: u64,
    query: &SearchQuery,
    asking: Vec<Asking>,
) {
    let mut tasks = JoinSet::new();
    for one in asking {
        let cache = cache.clone();
        let query = query.clone();
        tasks.spawn(async move {
            let result = ask_server(&cache, &query, &one).await;
            (one.account_id, result)
        });
    }
    while let Some(Ok((account_id, result))) = tasks.join_next().await {
        let _ = tx.send(BgResult::Search(SearchResult::Server {
            lane_epoch,
            account_id,
            result,
        }));
    }
}

async fn ask_server(
    cache: &CacheHandle,
    query: &SearchQuery,
    one: &Asking,
) -> Result<SearchPage, Failure> {
    let Some(client) = &one.client else {
        return Err(Failure {
            recovery: Recovery::Reconnect,
            message: "not connected".into(),
        });
    };
    let folders = match one.folders.is_empty() {
        true => cache
            .load_folders(one.account_id.clone())
            .await
            .unwrap_or_default(),
        false => one.folders.clone(),
    };
    let filter = match query.account_search(&folders) {
        Ok(AccountSearch::Ask(filter)) => filter,
        // `in:all` with a folder this account doesn't have: no hits.
        Ok(AccountSearch::Skip) => {
            return Ok(SearchPage {
                hits: Vec::new(),
                total: Some(0),
                next: None,
            });
        }
        Err(e) => {
            return Err(Failure {
                recovery: Recovery::Permanent,
                message: e.to_string(),
            });
        }
    };
    email::search(client, &filter, &one.from, PAGE)
        .await
        .map_err(Failure::from)
}

fn next_order(order: SearchOrder) -> SearchOrder {
    match order {
        SearchOrder::Newest => SearchOrder::Oldest,
        SearchOrder::Oldest => SearchOrder::Relevance,
        SearchOrder::Relevance => SearchOrder::Newest,
    }
}

/// The order, as the list's title shows it.
pub fn order_label(order: SearchOrder) -> &'static str {
    match order {
        SearchOrder::Newest => "newest first",
        SearchOrder::Oldest => "oldest first",
        SearchOrder::Relevance => "best match first",
    }
}

/// The status line for `rows` rows with the servers at `status`.
fn summary(rows: usize, status: &ServerStatus, label: impl Fn(&str) -> String) -> String {
    let count = match rows {
        1 => "1 result".to_string(),
        n => format!("{n} results"),
    };
    match status {
        ServerStatus::NotAsked => format!("{count} cached · Enter asks the server"),
        ServerStatus::Asking => format!("{count} · asking the server…"),
        ServerStatus::Answered { more, failed } => {
            let mut line = count;
            if *more {
                line.push_str(" · more at the end of the list");
            }
            for (account_id, response) in failed {
                line.push_str(&format!(
                    " · {}: cached only, {}",
                    label(account_id),
                    what_to_do(*response)
                ));
            }
            line
        }
    }
}

fn what_to_do(response: Response) -> &'static str {
    match response {
        Response::Reconnect => "not connected",
        Response::PromptCredentials => "sign in again",
        Response::RetryLater => "server busy, try again",
        Response::Resync | Response::Report => "server search failed",
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
