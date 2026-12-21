//! A message's own HTML, fetched when the reader asks for it (#35).
//!
//! The safe view is markdown made from the HTML when the body is fetched;
//! the HTML itself is never cached. "Show original" fetches it again,
//! with the inline parts its `cid:` references name, and puts it through
//! `prepare_original` (every `<link>` but a stylesheet removed, #119)
//! before any renderer sees it. Nothing here is stored.

pub use neverlight_mail_html_safe_md::OriginalLink;
use serde_json::Value;

use crate::engine::client::{JmapClient, JmapError};
use crate::engine::trust::{Dmarc, provider};

/// The largest inline part fetched for the original; a bigger one is left
/// out (its image shows as missing).
const MAX_PART_BYTES: u64 = 10 * 1024 * 1024;

/// All of a message's inline parts together; the rest are left out.
const MAX_PARTS_BYTES: u64 = 25 * 1024 * 1024;

/// What "Show original" has to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OriginalBody {
    /// The HTML, ready for a renderer, and its inline parts.
    Html(Original),
    /// The message has no HTML part: the safe view is all there is.
    NoHtml,
    /// The HTML can't be prepared (`prepare_original`'s reason); the
    /// frontend keeps the safe view.
    Unshowable(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Original {
    pub html: String,
    pub parts: Vec<InlinePart>,
    /// Its web and mail links, in order, each once: for a frontend that
    /// shows the original as an image and lists them (the TUI, #36).
    pub links: Vec<OriginalLink>,
    /// Its From addresses, lowercased, as the server parsed them (#215).
    pub from: Vec<String>,
    /// DMARC as the account's own mail server recorded it (#215).
    pub dmarc: Dmarc,
}

/// A part the HTML can show as `cid:<content_id>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlinePart {
    /// Without the angle brackets.
    pub content_id: String,
    pub mime_type: String,
    pub data: Vec<u8>,
}

/// Fetch `email_id`'s original HTML and inline parts.
pub async fn get_original(client: &JmapClient, email_id: &str) -> Result<OriginalBody, JmapError> {
    let call = client.method(
        "Email/get",
        serde_json::json!({
            "ids": [email_id],
            "properties": ["id", "htmlBody", "bodyValues", "attachments", "from",
                           "header:Authentication-Results:asText:all"],
            "fetchHTMLBodyValues": true,
            "bodyProperties": ["partId", "blobId", "type", "cid", "size"],
        }),
        "o0",
    );
    let resp = client.call(vec![call]).await?;
    let email = resp
        .method_responses
        .first()
        .and_then(|r| r.1.get("list"))
        .and_then(Value::as_array)
        .and_then(|list| list.first())
        .ok_or_else(|| JmapError::Protocol("Email not found".into()))?;

    let Some(html) = html_of(email) else {
        return Ok(OriginalBody::NoHtml);
    };
    let html = match neverlight_mail_html_safe_md::prepare_original(&html) {
        Ok(html) => html,
        Err(why) => return Ok(OriginalBody::Unshowable(why.to_string())),
    };
    let mut parts = Vec::new();
    for part in inline_parts(email) {
        match client.download_blob(&part.blob_id).await {
            Ok(data) => parts.push(InlinePart {
                content_id: part.content_id,
                mime_type: part.mime_type,
                data,
            }),
            Err(e) => log::warn!(
                "Leaving out inline part {} of the original: {e}",
                part.content_id
            ),
        }
    }
    let links = neverlight_mail_html_safe_md::original_links(&html);
    Ok(OriginalBody::Html(Original {
        html,
        parts,
        links,
        from: from_of(email),
        dmarc: Dmarc::read(&authentication_results(email), provider::of_client(client)),
    }))
}

/// The message's HTML: its `htmlBody` parts of type `text/html`, in order.
fn html_of(email: &Value) -> Option<String> {
    let values = email.get("bodyValues").and_then(Value::as_object)?;
    let parts = email.get("htmlBody").and_then(Value::as_array)?;
    let html: String = parts
        .iter()
        .filter(|p| part_type(p) == "text/html")
        .filter_map(|p| p.get("partId").and_then(Value::as_str))
        .filter_map(|id| values.get(id)?.get("value")?.as_str())
        .collect();
    (!html.is_empty()).then_some(html)
}

/// The From addresses, lowercased.
fn from_of(email: &Value) -> Vec<String> {
    email
        .get("from")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| a.get("email").and_then(Value::as_str))
        .map(|e| e.trim().to_lowercase())
        .collect()
}

/// Every `Authentication-Results` header, in message order.
pub(crate) fn authentication_results(email: &Value) -> Vec<String> {
    email
        .get("header:Authentication-Results:asText:all")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// A part to fetch for the original.
#[derive(Debug, PartialEq, Eq)]
struct PartRef {
    content_id: String,
    mime_type: String,
    blob_id: String,
}

/// The parts the HTML can reference: those with a Content-ID, in `htmlBody`
/// or `attachments`, that are images, audio or video, each once, within the
/// size limits.
fn inline_parts(email: &Value) -> Vec<PartRef> {
    let mut refs: Vec<PartRef> = Vec::new();
    let mut total = 0u64;
    let candidates = ["htmlBody", "attachments"]
        .iter()
        .filter_map(|key| email.get(*key).and_then(Value::as_array))
        .flatten();
    for part in candidates {
        let mime_type = part_type(part);
        if !["image/", "audio/", "video/"]
            .iter()
            .any(|m| mime_type.starts_with(m))
        {
            continue;
        }
        let Some(cid) = part.get("cid").and_then(Value::as_str) else {
            continue;
        };
        let content_id = cid
            .trim()
            .trim_start_matches('<')
            .trim_end_matches('>')
            .to_string();
        let Some(blob_id) = part.get("blobId").and_then(Value::as_str) else {
            continue;
        };
        if content_id.is_empty() || refs.iter().any(|r| r.content_id == content_id) {
            continue;
        }
        let size = part.get("size").and_then(Value::as_u64).unwrap_or(0);
        if size > MAX_PART_BYTES || total + size > MAX_PARTS_BYTES {
            continue;
        }
        total += size;
        refs.push(PartRef {
            content_id,
            mime_type,
            blob_id: blob_id.to_string(),
        });
    }
    refs
}

/// A part's type, lowercased.
fn part_type(part: &Value) -> String {
    part.get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase()
}

#[cfg(test)]
#[path = "original_tests.rs"]
mod tests;
