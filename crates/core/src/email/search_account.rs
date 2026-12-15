//! One account's part of a search (#222): what every frontend asks a server
//! for a query, so none decides it on its own. The frontend runs it in its
//! own task, one per account, and hands the answer to `search::Results`.

use crate::engine::client::JmapClient;
use crate::engine::error::{Failure, JmapError, Recovery};
use crate::engine::models::Folder;
use crate::engine::search::{AccountSearch, SearchQuery};
use crate::engine::store::CacheHandle;

use super::search::{SearchFrom, SearchPage, search};

/// `query`'s page `from` on `account_id`'s server, at most `limit` hits.
///
/// - No client (not connected): a `Reconnect` failure, so `Results` keeps
///   the cache's rows and says why.
/// - `folders`: the account's, if the frontend has them loaded; empty, the
///   cache's are read (`in:` needs them).
/// - Under `in:all`, an account without the folder `in:` names has no hits:
///   an empty last page. Searching one account, that's a `Permanent`
///   failure (`SearchError::UnknownFolder`).
pub async fn search_account(
    client: Option<&JmapClient>,
    cache: &CacheHandle,
    account_id: &str,
    folders: &[Folder],
    query: &SearchQuery,
    from: &SearchFrom,
    limit: u32,
) -> Result<SearchPage, Failure> {
    let Some(client) = client else {
        return Err(Failure {
            recovery: Recovery::Reconnect,
            message: "Not connected".into(),
        });
    };
    let cached;
    let folders = match folders.is_empty() {
        true => {
            cached = cache
                .load_folders(account_id.to_string())
                .await
                .map_err(|e| Failure::from(JmapError::from(e)))?;
            &cached
        }
        false => folders,
    };
    let filter = match query.account_search(folders) {
        Ok(AccountSearch::Ask(filter)) => filter,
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
    search(client, &filter, from, limit)
        .await
        .map_err(Failure::from)
}

#[cfg(test)]
#[path = "search_account_tests.rs"]
mod tests;
