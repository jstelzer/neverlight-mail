//! What a client knows of the rules across its accounts (#339): each
//! account's last look (`load`), where they are (`settle`), and the rules
//! its syncs run, published once every account it waits for was looked at.
//! Every client keeps one; each decides when that is, since only it knows
//! which accounts are still connecting.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;

use super::format::RuleSet;
use super::run::{Run, Settled, settle, skip_new, sort_new};
use super::store::{Found, Version};
use crate::engine::account_identity::ServerIdentity;
use crate::engine::client::JmapClient;
use crate::engine::store::CacheHandle;
use crate::engine::sync::EmailChanges;

/// The rules a sync runs.
#[derive(Debug, Clone)]
enum Now {
    /// Not every account has been looked at yet.
    Unsettled,
    /// As far as the looks tell.
    Settled(Rules),
}

/// The rules as published.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Rules {
    #[default]
    /// Not known: not published in time, or no rules were found and an
    /// account that may hold them couldn't be read. New mail waits (#388).
    Unknown,
    /// None to run: no account holds any, several do, or this app can't
    /// read them.
    NoRules,
    Run(Arc<RuleSet>),
}

impl Rules {
    pub fn runs(&self) -> Option<&RuleSet> {
        match self {
            Self::Run(set) => Some(set),
            Self::Unknown | Self::NoRules => None,
        }
    }
}

/// Each account's last look, by the client's key for it.
pub struct Looks<K> {
    found: HashMap<K, Found>,
    failed: HashMap<K, String>,
    now: watch::Sender<Now>,
}

impl<K> Default for Looks<K> {
    fn default() -> Self {
        Self {
            found: HashMap::new(),
            failed: HashMap::new(),
            now: watch::Sender::new(Now::Unsettled),
        }
    }
}

impl<K: Clone + Eq + Hash> Looks<K> {
    /// Take a look's result. A failed look keeps what the account held
    /// before, so a home that can't be read for a moment keeps its rules.
    pub fn take(&mut self, key: K, result: Result<Found, String>) {
        match result {
            Ok(found) => {
                self.failed.remove(&key);
                self.found.insert(key, found);
            }
            Err(why) => {
                self.failed.insert(key, why);
            }
        }
    }

    /// After a save in `key`'s account; published at once.
    pub fn saved(&mut self, key: K, set: RuleSet, version: Version) {
        self.failed.remove(&key);
        self.found.insert(key, Found::Rules { set, version });
        self.publish();
    }

    /// A removed account.
    pub fn forget<Q: ?Sized + Eq + Hash>(&mut self, key: &Q)
    where
        K: Borrow<Q>,
    {
        self.found.remove(key);
        self.failed.remove(key);
    }

    pub fn looked_at<Q: ?Sized + Eq + Hash>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.found.contains_key(key) || self.failed.contains_key(key)
    }

    /// Where the rules are, from the last looks.
    pub fn settled(&self) -> Settled<K> {
        settle(self.found.iter().map(|(k, f)| (k.clone(), f.clone())))
    }

    /// The version a save in `key`'s account replaces: none for one never
    /// looked at or holding a newer format.
    pub fn version_in<Q: ?Sized + Eq + Hash>(&self, key: &Q) -> Option<Version>
    where
        K: Borrow<Q>,
    {
        match self.found.get(key)? {
            Found::Nothing(version)
            | Found::Rules { version, .. }
            | Found::Unreadable { version, .. } => Some(version.clone()),
            Found::Newer { .. } => None,
        }
    }

    /// Why each failed look failed.
    pub fn failures(&self) -> impl Iterator<Item = (&K, &String)> {
        self.failed.iter()
    }

    /// Give syncs the rules as they stand. Call once every account the
    /// client waits for was looked at, and after each look from then on.
    pub fn publish(&self) {
        let unread = self.failed.keys().any(|k| !self.found.contains_key(k));
        let rules = match self.settled().runs() {
            Some(set) => Rules::Run(Arc::new(set.clone())),
            None if unread => Rules::Unknown,
            None => Rules::NoRules,
        };
        self.now.send_replace(Now::Settled(rules));
    }

    /// Whether `publish` has been called.
    pub fn published(&self) -> bool {
        matches!(*self.now.borrow(), Now::Settled(_))
    }

    /// For a sync: the rules, once published.
    pub fn watcher(&self) -> Watcher {
        Watcher(self.now.subscribe())
    }
}

/// The rules as a sync sees them.
#[derive(Debug, Clone)]
pub struct Watcher(watch::Receiver<Now>);

impl Watcher {
    /// The rules once published; unknown if that takes longer than `wait`.
    pub async fn rules(mut self, wait: Duration) -> Rules {
        let published = self.0.wait_for(|now| matches!(now, Now::Settled(_)));
        match tokio::time::timeout(wait, published).await {
            Ok(Ok(now)) => match &*now {
                Now::Settled(rules) => rules.clone(),
                Now::Unsettled => Rules::Unknown,
            },
            _ => {
                log::warn!("Sorting rules not found in time: new mail waits for a later sync");
                Rules::Unknown
            }
        }
    }
}

/// How long a sync waits for the rules before it goes on; its new mail is
/// sorted by a later one.
pub const SETTLE_WAIT: Duration = Duration::from_secs(30);

/// Sort the mail a sync found created (`changes`) with the rules `watcher`
/// gives; a line for each message they couldn't change, or for the run's
/// failure, for the client to show. Mail a failed run didn't reach, or
/// found while the rules weren't known, comes with the next sync's.
pub async fn sort_created(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    changes: &EmailChanges,
    watcher: Watcher,
) -> Vec<String> {
    let EmailChanges::Applied { created, .. } = changes else {
        return Vec::new();
    };
    if created.is_empty() {
        return Vec::new();
    }
    let set = match watcher.rules(SETTLE_WAIT).await {
        Rules::Unknown => return Vec::new(),
        Rules::NoRules => {
            return match skip_new(cache, account_id, created).await {
                Ok(()) => Vec::new(),
                Err(e) => vec![format!("Sorting new mail failed: {e}")],
            };
        }
        Rules::Run(set) => set,
    };
    let identity = ServerIdentity::of_client(client);
    let run = Run {
        client,
        cache,
        account_id,
        identity: &identity,
        rules: &set,
    };
    match sort_new(&run, created).await {
        Ok(sorted) => sorted
            .failed
            .into_iter()
            .map(|n| format!("A sorting rule couldn't change a message: {}", n.why))
            .collect(),
        Err(e) => vec![format!("Sorting new mail failed: {e}")],
    }
}

#[cfg(test)]
#[path = "looks_tests.rs"]
mod tests;
