//! One list of search results (#222 step 4): the cache's hits at once, the
//! servers' merged in as their pages come.
//!
//! Synchronous, no I/O, as `policy` is (#17): each frontend runs the cache's
//! search and each account's server search with its own tasks and hands
//! what comes back to [`Results`], which decides the rows and what to say
//! about the servers.
//!
//! - One row per thread, per account: the cache's hits are collapsed to the
//!   first of each thread in the search's order, as the server collapses
//!   its own (`collapseThreads`).
//! - A thread found by both keeps one row, marked [`Found::Both`].
//! - By date, a thread only a server found goes where its date puts it, so
//!   rows can appear between ones already shown as pages arrive. By
//!   relevance, the cache's ranked rows come first (only the cache ranks),
//!   then the servers' others, newest first.
//! - A server that fails leaves the cache's rows, and [`policy`] says what
//!   to do about it.
//!
//! [`policy`]: crate::engine::policy

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::engine::email::{SearchFrom, SearchPage, Snippet};
use crate::engine::error::Recovery;
use crate::engine::models::MessageSummary;
use crate::engine::policy::{Doing, Response, respond};
use crate::engine::search::SearchOrder;

/// Where a row's thread was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    Cache,
    Server,
    Both,
}

/// A thread the search found.
#[derive(Debug, Clone)]
pub struct SearchRow {
    /// The email that stands for the thread; its `account_id` is set.
    pub email: MessageSummary,
    /// What matched, when a server said and it's about this email.
    pub snippet: Option<Snippet>,
    pub found: Found,
}

/// Where the servers' side of the search stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerStatus {
    /// No server asked yet: the rows are the cache's.
    NotAsked,
    /// At least one server hasn't answered yet.
    Asking,
    /// Every server asked has answered or failed.
    Answered {
        /// Some server has another page ([`Results::more`]).
        more: bool,
        /// The accounts whose server failed, and what to do about each.
        /// Their mail in the rows is the cache's only.
        failed: Vec<(String, Response)>,
    },
}

#[derive(Debug, Clone)]
enum Server {
    Asking,
    More(SearchFrom),
    Done,
    Failed(Response),
}

/// The rows of one search, in its order.
#[derive(Debug, Clone)]
pub struct Results {
    order: SearchOrder,
    rows: Vec<Row>,
    servers: BTreeMap<String, Server>,
}

#[derive(Debug, Clone)]
struct Row {
    row: SearchRow,
    /// Its place in the cache's results, which are already in the order.
    cache_rank: Option<usize>,
    listed: Listed,
}

/// Whether a row is in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Listed {
    Shown,
    /// Its thread is being moved out of the results (#236): hidden until
    /// the move fails, kept so a server's page doesn't bring it back.
    MovedAway,
}

impl Results {
    /// The cache's hits for the search (`CacheHandle::search`), in `order`.
    pub fn new(order: SearchOrder, cached: Vec<MessageSummary>) -> Results {
        let mut results = Results {
            order,
            rows: Vec::new(),
            servers: BTreeMap::new(),
        };
        for email in cached {
            if results.position(&email).is_some() {
                continue; // a thread's first hit stands for it
            }
            let cache_rank = Some(results.rows.len());
            results.rows.push(Row {
                row: SearchRow {
                    email,
                    snippet: None,
                    found: Found::Cache,
                },
                cache_rank,
                listed: Listed::Shown,
            });
        }
        results
    }

    /// `account_id`'s server has been asked.
    pub fn asking(&mut self, account_id: &str) {
        self.servers.insert(account_id.to_string(), Server::Asking);
    }

    /// A page from `account_id`'s server (`email::search`).
    pub fn server_page(&mut self, account_id: &str, page: SearchPage) {
        for hit in page.hits {
            let email = MessageSummary {
                account_id: account_id.to_string(),
                ..hit.email
            };
            let snippet_for = email.email_id.clone();
            let Some(at) = self.position(&email) else {
                self.rows.push(Row {
                    row: SearchRow {
                        email,
                        snippet: hit.snippet,
                        found: Found::Server,
                    },
                    cache_rank: None,
                    listed: Listed::Shown,
                });
                continue;
            };
            let row = &mut self.rows[at].row;
            row.found = match row.found {
                Found::Cache | Found::Both => Found::Both,
                Found::Server => Found::Server,
            };
            // By date, the thread stands as whichever email comes first;
            // by relevance, as the one the cache ranked.
            let server_first = match self.order {
                SearchOrder::Newest => email.timestamp > row.email.timestamp,
                SearchOrder::Oldest => email.timestamp < row.email.timestamp,
                SearchOrder::Relevance => false,
            };
            if server_first {
                row.email = email;
            }
            if row.email.email_id == snippet_for {
                row.snippet = hit.snippet;
            }
        }
        let state = match page.next {
            Some(next) => Server::More(next),
            None => Server::Done,
        };
        self.servers.insert(account_id.to_string(), state);
        self.sort();
    }

    /// `account_id`'s server failed with `recovery`.
    pub fn server_failed(&mut self, account_id: &str, recovery: Recovery) {
        let response = respond(recovery, Doing::Sync);
        self.servers
            .insert(account_id.to_string(), Server::Failed(response));
    }

    /// The rows, in the search's order.
    pub fn rows(&self) -> impl Iterator<Item = &SearchRow> {
        self.rows
            .iter()
            .filter(|r| r.listed == Listed::Shown)
            .map(|r| &r.row)
    }

    /// The row of thread `thread_id` in `account_id`, if it's listed: how a
    /// list row finds its snippet, never by place (#236).
    pub fn row(&self, account_id: &str, thread_id: &str) -> Option<&SearchRow> {
        let at = self.thread_position(account_id, thread_id)?;
        let row = &self.rows[at];
        (row.listed == Listed::Shown).then_some(&row.row)
    }

    /// The thread is being moved out of the list: it leaves the rows, and
    /// a later page doesn't bring it back.
    pub fn hide_thread(&mut self, account_id: &str, thread_id: &str) {
        self.set_listed(account_id, thread_id, Listed::MovedAway);
    }

    /// The move failed: the thread is back in its place.
    pub fn unhide_thread(&mut self, account_id: &str, thread_id: &str) {
        self.set_listed(account_id, thread_id, Listed::Shown);
    }

    fn set_listed(&mut self, account_id: &str, thread_id: &str, listed: Listed) {
        if let Some(at) = self.thread_position(account_id, thread_id) {
            self.rows[at].listed = listed;
        }
    }

    /// The accounts whose server has another page, and where it starts.
    pub fn more(&self) -> Vec<(String, SearchFrom)> {
        self.servers
            .iter()
            .filter_map(|(account, server)| match server {
                Server::More(next) => Some((account.clone(), next.clone())),
                _ => None,
            })
            .collect()
    }

    pub fn server_status(&self) -> ServerStatus {
        if self.servers.is_empty() {
            return ServerStatus::NotAsked;
        }
        if self.servers.values().any(|s| matches!(s, Server::Asking)) {
            return ServerStatus::Asking;
        }
        ServerStatus::Answered {
            more: self.servers.values().any(|s| matches!(s, Server::More(_))),
            failed: self
                .servers
                .iter()
                .filter_map(|(account, server)| match server {
                    Server::Failed(response) => Some((account.clone(), *response)),
                    _ => None,
                })
                .collect(),
        }
    }

    /// The row of `email`'s thread in its account, if there's one.
    fn position(&self, email: &MessageSummary) -> Option<usize> {
        self.thread_position(&email.account_id, thread_of(email))
    }

    fn thread_position(&self, account_id: &str, thread_id: &str) -> Option<usize> {
        self.rows.iter().position(|r| {
            r.row.email.account_id == account_id && thread_of(&r.row.email) == thread_id
        })
    }

    fn sort(&mut self) {
        match self.order {
            SearchOrder::Newest => self.rows.sort_by_key(|r| Reverse(r.row.email.timestamp)),
            SearchOrder::Oldest => self.rows.sort_by_key(|r| r.row.email.timestamp),
            // The cache's ranked rows in their rank, then the rest newest
            // first.
            SearchOrder::Relevance => self.rows.sort_by_key(|r| match r.cache_rank {
                Some(rank) => (false, rank, Reverse(0)),
                None => (true, 0, Reverse(r.row.email.timestamp)),
            }),
        }
    }
}

/// An email's thread, or the email alone if the server gave none.
fn thread_of(email: &MessageSummary) -> &str {
    email.thread_id.as_deref().unwrap_or(&email.email_id)
}

#[cfg(test)]
#[path = "results_tests.rs"]
mod tests;
