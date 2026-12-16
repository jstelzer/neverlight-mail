//! Search (#222): the cache's hits as the query is typed, then on Enter each
//! server's, merged by core's `search::Results` into one row per thread.
//!
//! The search bar searches the cache on every change; a query it finds
//! nothing for gets core's "did you mean" under it. Enter asks the server
//! (every account's under `in:all`, core `SearchQuery::accounts`), one task
//! per account through core `email::search_account`, each page merged as it
//! comes. The results' header picks the order; "Load more" asks the servers
//! for their next page.

use cosmic::app::Task;
use cosmic::widget;
use futures::future::{AbortHandle, Abortable};

use neverlight_mail_core::email::{self, SearchFrom, SearchPage};
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::{MessageSummary, ThreadSummary};
use neverlight_mail_core::policy::Response;
use neverlight_mail_core::search::{
    Results, SearchOrder, SearchQuery, SearchRow, ServerStatus, Suggestion,
};

use super::{AppModel, ComposePhase, ListEnd, Message, Phase, SearchPhase};

/// Hits asked of a server at a time.
const PAGE: u32 = 50;

/// The orders the results' header offers, as it lists them.
pub(crate) const ORDERS: [(SearchOrder, &str); 3] = [
    (SearchOrder::Newest, "Newest first"),
    (SearchOrder::Oldest, "Oldest first"),
    (SearchOrder::Relevance, "Best match first"),
];

/// The search language (core `SearchQuery`), as the `?` list shows it.
pub(crate) const OPERATORS: &[(&str, &str)] = &[
    ("word", "Anywhere; 3+ letters also match words they start"),
    ("\"q3 plan\"", "These words, in this order"),
    (
        "from: to: cc: subject:",
        "A word or \"phrase\" in that field",
    ),
    ("in:inbox", "A folder, by name, path or role"),
    ("in:all", "Every account (with in:, that folder in each)"),
    ("has:attachment", "Mail with attachments"),
    ("is:unread / read / starred", "By its flags"),
    ("before: / after:", "A day, YYYY-MM-DD, local time"),
    ("-term", "Excludes any of these"),
];

/// The search being typed or looked at.
#[derive(Default)]
pub(crate) struct SearchState {
    pub(crate) query: String,
    pub(crate) order: SearchOrder,
    /// The merged rows, once the cache has answered the current query.
    pub(crate) results: Option<Results>,
    /// "Did you mean", while the cache finds nothing.
    pub(crate) suggestion: Option<Suggestion>,
    /// Results of an older query or order are dropped.
    epoch: u64,
    aborts: Vec<AbortHandle>,
    /// The accounts to ask once the cache has answered (after Enter).
    asking: Vec<String>,
}

/// What the list shows of a search.
pub(crate) struct SearchList<'a> {
    pub(crate) query: &'a str,
    pub(crate) order: SearchOrder,
    pub(crate) suggestion: Option<&'a str>,
    /// For each list row, its thread's merge (found by the thread, never
    /// by place: a moved thread leaves the list first, #236) and the
    /// account's label when it isn't the active one.
    pub(crate) rows: Vec<Option<(&'a SearchRow, Option<&'a str>)>>,
    /// A server has another page.
    pub(crate) more: bool,
    /// What the rows cover, until a server answers (#233).
    pub(crate) coverage: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Servers {
    Skip,
    Ask,
}

impl AppModel {
    pub(super) fn handle_search(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SearchActivate => {
                if self.setup_model.is_some()
                    || self.compose_phase.is_open()
                    || self.search_phase.is_focused()
                {
                    return Task::none();
                }
                // The current search's words are kept, to refine.
                self.search_phase = SearchPhase::InputFocused;
                return widget::text_input::focus(crate::ui::message_list::search_input_id());
            }
            Message::SearchQueryChanged(query) => {
                self.search.query = query;
                return self.run_search(Servers::Skip);
            }
            Message::SearchExecute => {
                if SearchQuery::parse(&self.search.query).is_empty() {
                    return Task::none();
                }
                self.search_phase = SearchPhase::Results;
                return self.run_search(Servers::Ask);
            }
            Message::SearchTakeSuggestion => {
                let Some(suggestion) = self.search.suggestion.take() else {
                    return Task::none();
                };
                self.search.query = suggestion.query;
                return self.run_search(Servers::Skip);
            }
            Message::SearchOrderChosen(index) => {
                let Some((order, _)) = ORDERS.get(index) else {
                    return Task::none();
                };
                self.search.order = *order;
                let servers = match self.search_phase {
                    SearchPhase::Results => Servers::Ask,
                    SearchPhase::Inactive | SearchPhase::InputFocused => Servers::Skip,
                };
                return self.run_search(servers);
            }
            Message::SearchCacheLoaded { epoch, result } => {
                return self.apply_cache_hits(epoch, result);
            }
            Message::SearchServerLoaded {
                epoch,
                account_id,
                result,
            } => self.apply_server_page(epoch, &account_id, result),
            Message::SearchMore => return self.search_more(),
            Message::SearchClear => {
                if self.search_phase.is_active() {
                    self.leave_search();
                    // Restore previous folder view
                    if let Some(acct_idx) = self.active_account
                        && let Some(folder_idx) = self.selected_folder
                    {
                        self.phase = Phase::Loading;
                        return self.dispatch(Message::SelectFolder(acct_idx, folder_idx));
                    }
                } else {
                    // Not searching — Escape cancels compose dialog
                    self.compose_phase = ComposePhase::Closed;
                }
            }
            _ => {}
        }
        Task::none()
    }

    /// What the list shows of the search, while one is up.
    pub(super) fn search_list(&self) -> Option<SearchList<'_>> {
        if !self.search_phase.is_active() {
            return None;
        }
        let active = self.active_account_id();
        let rows: Vec<_> = self
            .threads
            .iter()
            .map(|thread| {
                let row = self
                    .search
                    .results
                    .as_ref()?
                    .row(&thread.account_id, &thread.thread_id)?;
                let label = (row.email.account_id != active)
                    .then(|| self.search_label(&row.email.account_id))
                    .flatten();
                Some((row, label))
            })
            .collect();
        let status = self.search.results.as_ref().map(|r| r.server_status());
        let more = matches!(status, Some(ServerStatus::Answered { more: true, .. }));
        let coverage = status.and_then(|status| coverage(&status, rows.len()));
        Some(SearchList {
            query: &self.search.query,
            order: self.search.order,
            suggestion: self.search.suggestion.as_ref().map(|s| s.query.as_str()),
            rows,
            more,
            coverage,
        })
    }

    fn search_label(&self, account_id: &str) -> Option<&str> {
        self.accounts
            .iter()
            .find(|a| a.config.id == account_id)
            .map(|a| a.config.label.as_str())
    }

    /// Drop the search (its order kept for the next), for the folder the
    /// user goes to.
    pub(super) fn leave_search(&mut self) {
        self.abort_search();
        self.search = SearchState {
            order: self.search.order,
            ..SearchState::default()
        };
        self.search_phase = SearchPhase::Inactive;
    }

    fn abort_search(&mut self) {
        for handle in self.search.aborts.drain(..) {
            handle.abort();
        }
    }

    /// The cache's hits for the query; after them, if `servers`, each
    /// server's.
    fn run_search(&mut self, servers: Servers) -> Task<Message> {
        self.abort_search();
        self.search.epoch = self.search.epoch.saturating_add(1);
        let epoch = self.search.epoch;
        let parsed = SearchQuery::parse(&self.search.query);
        if parsed.is_empty() {
            self.search.results = None;
            self.search.suggestion = None;
            self.threads.clear();
            self.selected_thread = None;
            return Task::none();
        }
        let active = self.active_account_id();
        self.search.asking = match servers {
            Servers::Skip => Vec::new(),
            Servers::Ask => {
                let every: Vec<&str> = self.accounts.iter().map(|a| a.config.id.as_str()).collect();
                parsed
                    .accounts(&active, &every)
                    .into_iter()
                    .map(str::to_string)
                    .collect()
            }
        };
        let Some(cache) = self.cache.clone() else {
            return Task::none();
        };
        let query = self.search.query.clone();
        let order = self.search.order;
        self.phase = Phase::Searching;
        let (abort, registration) = AbortHandle::new_pair();
        self.search.aborts.push(abort);
        cosmic::task::future(async move {
            let search = async {
                let found = cache
                    .search(active.clone(), query.clone(), order)
                    .await
                    .map_err(|e| e.to_string())?;
                let suggestion = match found.is_empty() {
                    true => cache.suggest(active, query).await.ok().flatten(),
                    false => None,
                };
                Ok((found, suggestion))
            };
            match Abortable::new(search, registration).await {
                Ok(result) => Message::SearchCacheLoaded { epoch, result },
                Err(_) => Message::Noop,
            }
        })
    }

    fn apply_cache_hits(
        &mut self,
        epoch: u64,
        result: Result<(Vec<MessageSummary>, Option<Suggestion>), String>,
    ) -> Task<Message> {
        if epoch != self.search.epoch {
            self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
            return Task::none();
        }
        let (found, suggestion) = match result {
            Ok(hits) => hits,
            Err(e) => {
                log::error!("Search failed: {e}");
                self.set_status_error(format!("Search failed: {e}"));
                return Task::none();
            }
        };
        let mut results = Results::new(self.search.order, found);
        let asking = std::mem::take(&mut self.search.asking);
        for account_id in &asking {
            results.asking(account_id);
        }
        self.search.results = Some(results);
        self.search.suggestion = suggestion;
        self.clear_error_surface();
        self.show_search_rows();
        let from = SearchFrom::Start(self.search.order);
        let tasks: Vec<Task<Message>> = asking
            .into_iter()
            .map(|account_id| self.ask_server(account_id, from.clone()))
            .collect();
        Task::batch(tasks)
    }

    fn apply_server_page(
        &mut self,
        epoch: u64,
        account_id: &str,
        result: Result<SearchPage, Failure>,
    ) {
        if epoch != self.search.epoch {
            self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
            return;
        }
        let Some(results) = &mut self.search.results else {
            return;
        };
        match result {
            Ok(page) => results.server_page(account_id, page),
            Err(failure) => results.server_failed(account_id, failure.recovery),
        }
        self.show_search_rows();
    }

    /// "Load more": each server's next page.
    fn search_more(&mut self) -> Task<Message> {
        let Some(results) = &mut self.search.results else {
            return Task::none();
        };
        let more = results.more();
        for (account_id, _) in &more {
            results.asking(account_id);
        }
        self.show_search_rows();
        let tasks: Vec<Task<Message>> = more
            .into_iter()
            .map(|(account_id, from)| self.ask_server(account_id, from))
            .collect();
        Task::batch(tasks)
    }

    /// One account's page of the search (core `email::search_account`).
    fn ask_server(&mut self, account_id: String, from: SearchFrom) -> Task<Message> {
        let Some(cache) = self.cache.clone() else {
            return Task::none();
        };
        let (client, folders) = match self.accounts.iter().find(|a| a.config.id == account_id) {
            Some(account) => (account.client.clone(), account.folders.clone()),
            None => (None, Vec::new()),
        };
        let query = SearchQuery::parse(&self.search.query);
        let epoch = self.search.epoch;
        let (abort, registration) = AbortHandle::new_pair();
        self.search.aborts.push(abort);
        cosmic::task::future(async move {
            let page = email::search_account(
                client.as_ref(),
                &cache,
                &account_id,
                &folders,
                &query,
                &from,
                PAGE,
            );
            match Abortable::new(page, registration).await {
                Ok(result) => Message::SearchServerLoaded {
                    epoch,
                    account_id,
                    result,
                },
                Err(_) => Message::Noop,
            }
        })
    }

    /// The list as the results stand, the selected thread kept selected.
    pub(super) fn show_search_rows(&mut self) {
        let Some(results) = &self.search.results else {
            return;
        };
        let kept = self
            .selected_thread
            .and_then(|i| self.threads.get(i))
            .map(|t| (t.account_id.clone(), t.thread_id.clone()));
        self.threads = results
            .rows()
            .map(|row| ThreadSummary::single(row.email.clone()))
            .collect();
        self.list_end = ListEnd::End;
        let status = results.server_status();
        self.selected_thread = kept.and_then(|(account, thread)| {
            self.threads
                .iter()
                .position(|t| t.account_id == account && t.thread_id == thread)
        });
        if self.selected_thread.is_none() {
            self.clear_conversation();
        }
        self.phase = match status {
            ServerStatus::Asking => Phase::Searching,
            ServerStatus::NotAsked | ServerStatus::Answered { .. } => Phase::Idle,
        };
        self.status_message = summary(self.threads.len(), &status, |id| {
            self.search_label(id).unwrap_or(id).to_string()
        });
    }
}

/// Under the search bar until a server answers: the rows come from this
/// device, whose bodies are only those of mail that was opened (#233). Once
/// every server asked has answered, nothing; a failed one is on the status
/// line.
fn coverage(status: &ServerStatus, rows: usize) -> Option<&'static str> {
    match (status, rows) {
        (ServerStatus::NotAsked, 0) => {
            Some("No matches on this device. Enter searches the server.")
        }
        (ServerStatus::NotAsked, _) => {
            Some("From this device: bodies only of mail you've opened. Enter searches the server.")
        }
        (ServerStatus::Asking, _) => Some("Searching the server…"),
        (ServerStatus::Answered { .. }, _) => None,
    }
}

/// The status line for `rows` rows with the servers at `status`.
fn summary(rows: usize, status: &ServerStatus, label: impl Fn(&str) -> String) -> String {
    let count = match rows {
        1 => "1 result".to_string(),
        n => format!("{n} results"),
    };
    match status {
        ServerStatus::NotAsked => format!("{count} in the cache · Enter asks the server"),
        ServerStatus::Asking => format!("{count} · asking the server…"),
        ServerStatus::Answered { failed, .. } => {
            let mut line = count;
            for (account_id, response) in failed {
                line.push_str(&format!(
                    " · {}: cached results only, {}",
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
        Response::RetryLater => "the server is busy, try again",
        Response::Resync | Response::Report => "the server's search failed",
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
