//! Which emails a mailbox holds, and which mailboxes an email is in (#331).

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::engine::client::{JmapClient, JmapError};

/// Emails asked for per `Email/query`.
const PAGE: usize = 500;

/// Every email in a mailbox, by ID. Mail that comes or goes between pages
/// may be missed: the caller checks that the mailbox is empty in the end.
pub(crate) async fn ids_in_mailbox(
    client: &JmapClient,
    mailbox_id: &str,
) -> Result<Vec<String>, JmapError> {
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    let mut position = 0;
    loop {
        let call = client.method(
            "Email/query",
            json!({
                "filter": { "inMailbox": mailbox_id },
                "sort": [{ "property": "receivedAt", "isAscending": false }],
                "position": position,
                "limit": PAGE,
            }),
            "mq0",
        );
        let resp = client.call(vec![call]).await?;
        let page = crate::engine::error::response(&resp, "mq0", "Email/query")?
            .get("ids")
            .and_then(Value::as_array)
            .ok_or_else(|| JmapError::Protocol("Missing ids in Email/query".into()))?;
        let before = ids.len();
        position += page.len();
        for id in page.iter().filter_map(Value::as_str) {
            if seen.insert(id.to_owned()) {
                ids.push(id.to_owned());
            }
        }
        // A server may give fewer than asked for, so only a page with
        // nothing new ends it.
        if ids.len() == before {
            return Ok(ids);
        }
    }
}

/// Each email's mailboxes, `maxObjectsInGet` at a time. An email that's
/// gone is left out.
pub(crate) async fn mailboxes_of(
    client: &JmapClient,
    email_ids: &[String],
) -> Result<Vec<(String, HashSet<String>)>, JmapError> {
    let mut all = Vec::with_capacity(email_ids.len());
    for chunk in email_ids.chunks(client.limits().max_objects_in_get) {
        let call = client.method(
            "Email/get",
            json!({ "ids": chunk, "properties": ["id", "mailboxIds"] }),
            "mg0",
        );
        let resp = client.call(vec![call]).await?;
        let list = crate::engine::error::response(&resp, "mg0", "Email/get")?
            .get("list")
            .and_then(Value::as_array)
            .ok_or_else(|| JmapError::Protocol("Missing list in Email/get".into()))?;
        all.extend(list.iter().filter_map(|email| {
            let id = email.get("id")?.as_str()?.to_owned();
            let mailboxes = email.get("mailboxIds")?.as_object()?;
            Some((id, mailboxes.keys().cloned().collect()))
        }));
    }
    Ok(all)
}
