//! Contacts (RFC 9610, #179): the account's address books, for recipient
//! suggestions in compose. Read-only. Every JMAP account the session lists
//! with the contacts capability is synced (on Fastmail, the user's own and
//! the organization's shared Global Address Book): `ContactCard/query` and
//! `/get` the first time, then `/changes`, as mail sync does. Only each
//! card's name and addresses are kept (`store/contacts.rs`); nothing else
//! of a card is fetched.
//!
//! A session offers it when an account lists the capability: a browser
//! sign-in that asked for its scope (#176), or an API token made with it.
//! Nothing is sent otherwise.

use serde_json::{Value, json};

use crate::engine::address::{format_address, last_entry_start};
use crate::engine::client::{JmapClient, MethodCall};
use crate::engine::error::JmapError;
use crate::engine::store::{CacheHandle, Saved, StateBase};

pub(crate) const CAP_CONTACTS: &str = "urn:ietf:params:jmap:contacts";

/// What's fetched of a card.
const PROPERTIES: [&str; 3] = ["id", "name", "emails"];

/// A full fetch starts over when the book changes between its pages; after
/// this many tries it fails, and the next sync tries again.
const FULL_FETCH_TRIES: usize = 5;

/// A suggested recipient: one of a card's addresses, with the card's name
/// (empty if it has none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    pub name: String,
    pub email: String,
}

impl Contact {
    /// What choosing it fills in: `Name <address>`, the name quoted where
    /// it must be (as compose's own addresses are), or the bare address.
    pub fn recipient(&self) -> String {
        format_address(Some(&self.name), &self.email)
    }
}

/// Whether the session offers contacts at all: an account lists them.
pub fn offered(client: &JmapClient) -> bool {
    !client.capability_accounts().contacts.is_empty()
}

/// Whether `contact` is one `typed` asks for, as `suggest_contacts` matches
/// in the cache: its address, or a word of its name, starts with it, case
/// aside. Blank matches every one. For filtering a list already loaded
/// (`CacheHandle::contacts`).
pub fn matches(contact: &Contact, typed: &str) -> bool {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return true;
    }
    let name = contact.name.to_lowercase();
    contact.email.to_lowercase().starts_with(&typed)
        || name.starts_with(&typed)
        || name.contains(&format!(" {typed}"))
}

/// What's being typed in a recipient field (To, Cc), to look up: the entry
/// after the last separator, trimmed. Empty right after one.
pub fn typing(field: &str) -> &str {
    field[last_entry_start(field)..].trim()
}

/// The field with the entry being typed replaced by `contact`, and a
/// separator after it, ready for the next.
pub fn complete(field: &str, contact: &Contact) -> String {
    let before = field[..last_entry_start(field)].trim_end();
    let gap = match before.is_empty() {
        true => "",
        false => " ",
    };
    format!("{before}{gap}{}, ", contact.recipient())
}

/// A card as the cache keeps it: its name and addresses, most preferred
/// first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Card {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) emails: Vec<String>,
}

/// One address book account's changes, saved together with its new state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BookChanges {
    /// A full fetch replaces what was cached for the book; changes don't.
    pub(crate) replace: Replace,
    pub(crate) upsert: Vec<Card>,
    pub(crate) destroyed: Vec<String>,
    pub(crate) state: String,
    /// The book's cached state the changes were asked against: saved only
    /// if it still is (#295, `tla/Contacts.tla`); another instance of the
    /// app, on the same cache, may have saved a newer answer since.
    pub(crate) base: StateBase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Replace {
    All,
    Changes,
}

/// What a sync did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactsSync {
    /// No account in the session offers contacts; nothing was sent, and
    /// what was cached for the account is gone.
    NotOffered,
    /// `books`: the accounts synced; `changed`: cards fetched or removed.
    Synced { books: usize, changed: usize },
}

/// Bring the cache's contacts for `account_id` (the local account) up to
/// date with every address book account the session lists.
pub async fn sync(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
) -> Result<ContactsSync, JmapError> {
    let books = client.capability_accounts().contacts;
    // Books the session no longer lists (an unshared one, a new sign-in
    // without the scope) leave the cache.
    cache
        .keep_contact_books(account_id.to_owned(), books.clone())
        .await?;
    if books.is_empty() {
        return Ok(ContactsSync::NotOffered);
    }
    let mut changed = 0;
    for book in &books {
        changed += sync_book(client, cache, account_id, book).await?;
    }
    Ok(ContactsSync::Synced {
        books: books.len(),
        changed,
    })
}

/// One address book account: its changes since the cached state, or all of
/// it the first time and whenever the server can't say what changed.
async fn sync_book(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    book: &str,
) -> Result<usize, JmapError> {
    let state = cache
        .contact_book_state(account_id.to_owned(), book.to_owned())
        .await?;
    let Some(mut since) = state else {
        return fetch_all(client, cache, account_id, book, StateBase(None)).await;
    };
    let mut changed = 0;
    loop {
        let page = match changes(client, book, &since).await {
            Ok(page) => page,
            Err(e) if e.is_cannot_calculate_changes() => {
                log::info!("ContactCard cannotCalculateChanges for {book}: fetching it all");
                return fetch_all(client, cache, account_id, book, StateBase(Some(since))).await;
            }
            Err(e) => return Err(e),
        };
        let ids: Vec<String> = page.created.into_iter().chain(page.updated).collect();
        let upsert = get_cards(client, book, &ids).await?;
        let found = upsert.len() + page.destroyed.len();
        let saved = cache
            .save_contact_book(
                account_id.to_owned(),
                book.to_owned(),
                BookChanges {
                    replace: Replace::Changes,
                    upsert,
                    destroyed: page.destroyed,
                    state: page.new_state.clone(),
                    base: StateBase(Some(since)),
                },
            )
            .await?;
        if saved == Saved::Stale {
            log::info!("ContactCard state for {book} moved under this sync: left to the next");
            return Ok(changed);
        }
        changed += found;
        if !page.has_more {
            return Ok(changed);
        }
        since = page.new_state;
    }
}

/// Every card in the book account: a page of ids at a time
/// (`ContactCard/query`), each page's cards fetched in the same request,
/// saved against `base` (the cached state, if any) with the first page's
/// state.
///
/// Every page must be at that state (#295, `tla/Contacts.tla`): pages go
/// by position, so a card created or removed between two moves the cards
/// after it, and the next page would skip one, or fetch one twice. A
/// skipped card that doesn't change again is in no later `/changes`. So
/// when a page's state differs, the fetch starts over.
async fn fetch_all(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    book: &str,
    base: StateBase,
) -> Result<usize, JmapError> {
    for _ in 0..FULL_FETCH_TRIES {
        let Some((cards, state)) = fetch_pages(client, book).await? else {
            log::info!("ContactCard state for {book} moved during a full fetch: starting over");
            continue;
        };
        let changed = cards.len();
        let saved = cache
            .save_contact_book(
                account_id.to_owned(),
                book.to_owned(),
                BookChanges {
                    replace: Replace::All,
                    upsert: cards,
                    destroyed: Vec::new(),
                    state,
                    base,
                },
            )
            .await?;
        if saved == Saved::Stale {
            log::info!("ContactCard state for {book} moved under this sync: left to the next");
            return Ok(0);
        }
        return Ok(changed);
    }
    Err(JmapError::Protocol(format!(
        "address book {book} changed during each of {FULL_FETCH_TRIES} full fetches"
    )))
}

/// Every page of the book and their state, or `None` if a page's state
/// differs from the first's.
async fn fetch_pages(
    client: &JmapClient,
    book: &str,
) -> Result<Option<(Vec<Card>, String)>, JmapError> {
    let page_size = client.limits().max_objects_in_get;
    let (mut cards, mut state, mut position) = (Vec::new(), None, 0);
    loop {
        let calls = vec![
            MethodCall(
                "ContactCard/query".into(),
                json!({
                    "accountId": book,
                    "position": position,
                    "limit": page_size,
                    "calculateTotal": true,
                }),
                "q".into(),
            ),
            MethodCall(
                "ContactCard/get".into(),
                json!({
                    "accountId": book,
                    "#ids": JmapClient::result_ref("q", "ContactCard/query", "/ids"),
                    "properties": PROPERTIES,
                }),
                "g".into(),
            ),
        ];
        let resp = client.call_with(&[CAP_CONTACTS], calls).await?;
        let answer = |id: &str| {
            resp.method_responses
                .iter()
                .find(|mc| mc.2 == id)
                .map(|mc| &mc.1)
                .ok_or_else(|| JmapError::Protocol(format!("No ContactCard answer {id}")))
        };
        let got = answer("g")?;
        let page_state = text(got, "state")?;
        if *state.get_or_insert_with(|| page_state.clone()) != page_state {
            return Ok(None);
        }
        cards.extend(parse_list(got)?);
        let query = answer("q")?;
        let ids = query
            .get("ids")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        position += ids;
        // Until the total; a server may page shorter than asked. Without a
        // total, a short page is the last. An empty page always is.
        let total = query.get("total").and_then(Value::as_u64);
        let done = match total {
            Some(total) => position as u64 >= total,
            None => ids < page_size,
        };
        if ids == 0 || done {
            break;
        }
    }
    let Some(state) = state else {
        return Err(JmapError::Protocol("ContactCard/get gave no state".into()));
    };
    Ok(Some((cards, state)))
}

struct Changes {
    created: Vec<String>,
    updated: Vec<String>,
    destroyed: Vec<String>,
    new_state: String,
    has_more: bool,
}

async fn changes(client: &JmapClient, book: &str, since: &str) -> Result<Changes, JmapError> {
    let call = MethodCall(
        "ContactCard/changes".into(),
        json!({ "accountId": book, "sinceState": since }),
        "c".into(),
    );
    let resp = client.call_with(&[CAP_CONTACTS], vec![call]).await?;
    let answer = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "c")
        .map(|mc| &mc.1)
        .ok_or_else(|| JmapError::Protocol("No ContactCard/changes answer".into()))?;
    let ids = |name: &str| -> Vec<String> {
        answer
            .get(name)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    Ok(Changes {
        created: ids("created"),
        updated: ids("updated"),
        destroyed: ids("destroyed"),
        new_state: text(answer, "newState")?,
        has_more: answer
            .get("hasMoreChanges")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

/// The cards `ids`, a request per `maxObjectsInGet`. One the server no
/// longer has is left out (it's in a later `/changes` as destroyed).
async fn get_cards(
    client: &JmapClient,
    book: &str,
    ids: &[String],
) -> Result<Vec<Card>, JmapError> {
    let mut cards = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(client.limits().max_objects_in_get) {
        let call = MethodCall(
            "ContactCard/get".into(),
            json!({ "accountId": book, "ids": chunk, "properties": PROPERTIES }),
            "g".into(),
        );
        let resp = client.call_with(&[CAP_CONTACTS], vec![call]).await?;
        let got = resp
            .method_responses
            .iter()
            .find(|mc| mc.2 == "g")
            .map(|mc| &mc.1)
            .ok_or_else(|| JmapError::Protocol("No ContactCard/get answer".into()))?;
        cards.extend(parse_list(got)?);
    }
    Ok(cards)
}

fn text(answer: &Value, name: &str) -> Result<String, JmapError> {
    answer
        .get(name)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| JmapError::Protocol(format!("A ContactCard answer without {name}")))
}

fn parse_list(got: &Value) -> Result<Vec<Card>, JmapError> {
    let list = got
        .get("list")
        .and_then(Value::as_array)
        .ok_or_else(|| JmapError::Protocol("ContactCard/get returned no list".into()))?;
    Ok(list.iter().filter_map(parse_card).collect())
}

/// A card's id, name and addresses; `None` without an id. A card with no
/// address (a group, a phone-only contact) is kept: a later change may give
/// it one, and it suggests nothing meanwhile.
pub(crate) fn parse_card(card: &Value) -> Option<Card> {
    Some(Card {
        id: card.get("id")?.as_str()?.to_owned(),
        name: card.get("name").map(display_name).unwrap_or_default(),
        emails: emails(card.get("emails")),
    })
}

/// The name to show (RFC 9553 §2.2.1): `full` if the card has one, else its
/// components. In order if `isOrdered`, with its separators; else given
/// names, then surnames, then a generation (Jr.), space-separated.
pub(crate) fn display_name(name: &Value) -> String {
    if let Some(full) = name.get("full").and_then(Value::as_str) {
        let full = full.trim();
        if !full.is_empty() {
            return full.to_owned();
        }
    }
    let components: Vec<(&str, &str)> = name
        .get("components")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|c| {
                    let kind = c.get("kind")?.as_str()?;
                    let value = c.get("value")?.as_str()?;
                    Some((kind, value))
                })
                .collect()
        })
        .unwrap_or_default();
    let ordered = name.get("isOrdered").and_then(Value::as_bool) == Some(true);
    if ordered {
        let separator = name
            .get("defaultSeparator")
            .and_then(Value::as_str)
            .unwrap_or(" ");
        let mut out = String::new();
        let mut gap = false;
        for (kind, value) in components {
            if kind == "separator" {
                out.push_str(value);
                gap = false;
                continue;
            }
            if gap {
                out.push_str(separator);
            }
            out.push_str(value);
            gap = true;
        }
        return out.trim().to_owned();
    }
    let of = |kinds: &[&str]| -> Vec<String> {
        components
            .iter()
            .filter(|(k, _)| kinds.contains(k))
            .map(|(_, v)| v.trim())
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .collect()
    };
    [
        of(&["given", "given2"]),
        of(&["surname", "surname2"]),
        of(&["generation"]),
    ]
    .concat()
    .join(" ")
}

/// A card's addresses (RFC 9553 §2.3.1), most preferred first: `pref` 1 is
/// the most, none the least; ties by the server's key.
fn emails(emails: Option<&Value>) -> Vec<String> {
    let Some(map) = emails.and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut found: Vec<(u64, &str, String)> = map
        .iter()
        .filter_map(|(key, e)| {
            let address = e.get("address")?.as_str()?.trim();
            let pref = e.get("pref").and_then(Value::as_u64).unwrap_or(u64::MAX);
            (!address.is_empty()).then(|| (pref, key.as_str(), address.to_owned()))
        })
        .collect();
    found.sort();
    let mut out: Vec<String> = Vec::with_capacity(found.len());
    for (_, _, address) in found {
        if !out.iter().any(|a| a.eq_ignore_ascii_case(&address)) {
            out.push(address);
        }
    }
    out
}

#[cfg(test)]
#[path = "contacts_tests.rs"]
mod tests;
