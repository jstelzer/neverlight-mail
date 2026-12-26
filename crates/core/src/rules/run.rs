//! Running the rules on new mail (#339): the mail a sync found created
//! (`EmailChanges::Applied`'s `created`) that's in the Inbox and not yet
//! handled. Mail moved back to the Inbox by hand is an update, not created,
//! so it isn't sorted again; mail that arrived while every client was closed
//! is created since each client's last sync, so it is.
//!
//! Each sorted message gets its moves and marks and the `$neverlight-sorted`
//! keyword in one `Email/set`, made with `ifInState`: two clients sorting at
//! once can't both act on it, and the one that reads again finds it handled
//! or out of the Inbox and leaves it. A message no rule matched is left as
//! it is. A refused change is reported, never dropped.
//!
//! The home account (the one holding the rules) is whichever holds the
//! rules message (`find_home`); the user picks one only for the first save.

use std::collections::HashSet;

use serde_json::{Map, Value, json};

use super::format::RuleSet;
use super::matching::{Address, Incoming, Mark, Outcome, Sender, sort};
use super::store::{Found, list};
use crate::engine::account_identity::ServerIdentity;
use crate::engine::client::JmapClient;
use crate::engine::email::authentication_results;
use crate::engine::error::{JmapError, MethodErrorKind, response};
use crate::engine::store::CacheHandle;
use crate::engine::trust::{Dmarc, provider};

/// Marks a message the rules handled.
pub(crate) const HANDLED: &str = "$neverlight-sorted";
/// Sorts tried before giving up on an account whose mail keeps changing.
const ATTEMPTS: usize = 3;

/// Which of the accounts holds the rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Home {
    /// None yet: the user picks one for the first save.
    Nothing,
    /// This one (its index).
    One(usize),
    /// More than one (their indexes): the user picks which to keep.
    Several(Vec<usize>),
}

/// Whether `client`'s account holds the rules message.
pub async fn holds_rules(client: &JmapClient) -> Result<bool, JmapError> {
    Ok(!list(client).await?.messages.is_empty())
}

/// What the rules are, from each account's `load`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settled<K> {
    /// No account holds any: a first save picks one.
    NoRules,
    /// More than one does (these): none run until the user keeps one.
    Several(Vec<K>),
    /// This account holds them, as found there.
    Home(K, Found),
}

impl<K> Settled<K> {
    /// The rules to run: none unless one account holds a readable set.
    pub fn runs(&self) -> Option<&RuleSet> {
        match self {
            Self::Home(_, Found::Rules { set, .. }) => Some(set),
            _ => None,
        }
    }
}

/// Where the rules are, from what `load` found in each account (`key`
/// names it for the caller).
pub fn settle<K>(found: impl IntoIterator<Item = (K, Found)>) -> Settled<K> {
    let mut holding: Vec<(K, Found)> = found
        .into_iter()
        .filter(|(_, found)| !matches!(found, Found::Nothing(_)))
        .collect();
    match holding.len() {
        0 => Settled::NoRules,
        1 => {
            let (key, found) = holding.remove(0);
            Settled::Home(key, found)
        }
        _ => Settled::Several(holding.into_iter().map(|(key, _)| key).collect()),
    }
}

/// Look for the rules in each account.
pub async fn find_home(clients: &[&JmapClient]) -> Result<Home, JmapError> {
    let mut holding = Vec::new();
    for (index, client) in clients.iter().enumerate() {
        if holds_rules(client).await? {
            holding.push(index);
        }
    }
    Ok(match holding.as_slice() {
        [] => Home::Nothing,
        [one] => Home::One(*one),
        _ => Home::Several(holding),
    })
}

/// What a run did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sorted {
    /// Each message a rule matched and that was changed, with what the
    /// rules did.
    pub done: Vec<(String, Outcome)>,
    /// Each one the server refused to change, and why.
    pub failed: Vec<NotSorted>,
}

/// A message the rules matched that wasn't changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotSorted {
    pub email_id: String,
    pub why: String,
}

/// Where a run is: the account, its cache id (for its contacts) and the
/// rules.
pub struct Run<'a> {
    pub client: &'a JmapClient,
    pub cache: &'a CacheHandle,
    pub account_id: &'a str,
    pub identity: &'a ServerIdentity,
    pub rules: &'a RuleSet,
}

/// Run the rules on `created`, the mail a sync found new. What a run
/// covered isn't handed out again: mail the rules changed, mail no rule
/// matched or that left the Inbox, and mail the server refused to change
/// (reported in `failed`, once). After a failure the rest waits for the
/// next sync (#388).
pub async fn sort_new(run: &Run<'_>, created: &[String]) -> Result<Sorted, JmapError> {
    let mut sorted = Sorted::default();
    if created.is_empty() {
        return Ok(sorted);
    }
    if run.rules.rules.is_empty() {
        skip_new(run.cache, run.account_id, created).await?;
        return Ok(sorted);
    }
    let contacts: HashSet<String> = run
        .cache
        .contacts(run.account_id.to_owned())
        .await?
        .into_iter()
        .map(|c| c.email.trim().to_lowercase())
        .collect();
    let limits = run.client.limits();
    let chunk = limits
        .max_objects_in_get
        .min(limits.max_objects_in_set)
        .max(1);
    for ids in created.chunks(chunk) {
        let part = sort_some(run, &contacts, ids).await?;
        skip_new(run.cache, run.account_id, ids).await?;
        sorted.done.extend(part.done);
        sorted.failed.extend(part.failed);
    }
    Ok(sorted)
}

/// There are no rules to run on `created`: rules made later don't sort it.
pub async fn skip_new(
    cache: &CacheHandle,
    account_id: &str,
    created: &[String],
) -> Result<(), JmapError> {
    Ok(cache
        .sorted_new(account_id.to_owned(), created.to_vec())
        .await?)
}

async fn sort_some(
    run: &Run<'_>,
    contacts: &HashSet<String>,
    ids: &[String],
) -> Result<Sorted, JmapError> {
    let mut attempt = 0;
    loop {
        attempt += 1;
        let read = read(run.client, ids).await?;
        let Some(inbox) = read.inbox else {
            return Ok(Sorted::default());
        };
        let provider = provider::of_client(run.client);
        let planned: Vec<(String, Outcome)> = read
            .emails
            .iter()
            .filter(|e| e["mailboxIds"][&inbox] == true && e["keywords"][HANDLED] != true)
            .filter_map(|e| {
                let id = e["id"].as_str()?.to_owned();
                let outcome = outcome(run, contacts, provider, e);
                (!outcome.matched.is_empty()).then_some((id, outcome))
            })
            .collect();
        if planned.is_empty() {
            return Ok(Sorted::default());
        }
        match apply(run.client, &read.state, &inbox, planned).await {
            Err(JmapError::Method {
                kind: MethodErrorKind::StateMismatch,
                ..
            }) if attempt < ATTEMPTS => {}
            done => return done,
        }
    }
}

/// The new mail as read, and the Inbox's id.
struct Read {
    inbox: Option<String>,
    state: String,
    emails: Vec<Value>,
}

async fn read(client: &JmapClient, ids: &[String]) -> Result<Read, JmapError> {
    let resp = client
        .call(vec![
            client.method(
                "Mailbox/query",
                json!({ "filter": { "role": "inbox" } }),
                "i",
            ),
            client.method(
                "Email/get",
                json!({
                    "ids": ids,
                    "properties": [
                        "mailboxIds", "keywords", "from", "to", "cc", "subject",
                        "header:List-Id:asText",
                        "header:Authentication-Results:asText:all",
                    ],
                }),
                "g",
            ),
        ])
        .await?;
    let inbox = response(&resp, "i", "Mailbox/query")?["ids"][0]
        .as_str()
        .map(str::to_owned);
    let got = response(&resp, "g", "Email/get")?;
    Ok(Read {
        inbox,
        state: got["state"].as_str().unwrap_or_default().to_owned(),
        emails: got["list"].as_array().cloned().unwrap_or_default(),
    })
}

/// What the rules do to one message.
fn outcome(
    run: &Run<'_>,
    contacts: &HashSet<String>,
    provider: Option<&str>,
    email: &Value,
) -> Outcome {
    let from = addresses(&email["from"]);
    let to: Vec<Address> = addresses(&email["to"])
        .into_iter()
        .chain(addresses(&email["cc"]))
        .collect();
    let sender = match from.as_slice() {
        [one] if contacts.contains(&one.email.trim().to_lowercase()) => Sender::Contact,
        _ => Sender::NotContact,
    };
    let dmarc = Dmarc::read(&authentication_results(email), provider);
    let incoming = Incoming {
        account: run.identity,
        from: &from,
        to: &to,
        subject: email["subject"].as_str().unwrap_or_default(),
        list_id: email["header:List-Id:asText"].as_str(),
        sender,
        dmarc: &dmarc,
    };
    sort(run.rules, &incoming)
}

fn addresses(list: &Value) -> Vec<Address> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            Some(Address {
                name: a["name"].as_str().map(str::to_owned),
                email: a["email"].as_str()?.to_owned(),
            })
        })
        .collect()
}

/// Make the planned changes, if the Email state is still `state`.
async fn apply(
    client: &JmapClient,
    state: &str,
    inbox: &str,
    planned: Vec<(String, Outcome)>,
) -> Result<Sorted, JmapError> {
    let update: Map<String, Value> = planned
        .iter()
        .map(|(id, outcome)| (id.clone(), Value::Object(patch(inbox, outcome))))
        .collect();
    let resp = client
        .call(vec![client.method(
            "Email/set",
            json!({ "ifInState": state, "update": update }),
            "s",
        )])
        .await?;
    let set = response(&resp, "s", "Email/set")?;
    let mut sorted = Sorted::default();
    for (id, outcome) in planned {
        match set["notUpdated"].get(&id) {
            Some(err) => sorted.failed.push(NotSorted {
                why: refusal(err),
                email_id: id,
            }),
            None => sorted.done.push((id, outcome)),
        }
    }
    Ok(sorted)
}

/// The `Email/set` patch for one message.
fn patch(inbox: &str, outcome: &Outcome) -> Map<String, Value> {
    let mut patch = Map::new();
    patch.insert(format!("keywords/{HANDLED}"), json!(true));
    for mark in &outcome.marks {
        let keyword = match mark {
            Mark::Read => "$seen",
            Mark::Starred => "$flagged",
        };
        patch.insert(format!("keywords/{keyword}"), json!(true));
    }
    if let Some(to) = outcome.move_to.as_deref().filter(|to| *to != inbox) {
        patch.insert(format!("mailboxIds/{inbox}"), Value::Null);
        patch.insert(format!("mailboxIds/{to}"), json!(true));
    }
    patch
}

fn refusal(err: &Value) -> String {
    let kind = err["type"].as_str().unwrap_or("unknown");
    match err["description"].as_str() {
        Some(description) => format!("{kind}: {description}"),
        None => kind.to_owned(),
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "run_pending_tests.rs"]
mod pending_tests;
