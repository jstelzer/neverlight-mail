//! `mailto:` links (RFC 6068, #330): what another app, or a link in a
//! message, asks compose to start with. The same rules in every frontend.
//!
//! The link is untrusted. It only fills compose: nothing is sent, fetched or
//! attached, and the sender is never set by it. The rules:
//!
//! - Recipients come from the path and from `to`, `cc` and `bcc` fields, and
//!   a repeated field adds to the list. Every address must parse
//!   (`Name <addr>` lists, as compose takes them).
//! - `subject` and `body`: the first one counts; a repeat is left out.
//! - Any other field (`from`, `in-reply-to`, `attachment`, ...) is left out.
//!   What's left out is named, so compose can say so (`notice`).
//! - Percent escapes decode as UTF-8 and `+` is a plus, not a space. A bad
//!   escape, bytes that aren't UTF-8, or a control character in a recipient
//!   or the subject (a line break there would start a new header) refuses
//!   the whole link. The body may have line breaks (CRLF becomes LF) and
//!   tabs, and no other control character.
//! - Anything after `#` is ignored, as RFC 6068 says.

use std::fmt;

use crate::engine::address::{format_address, parse_address_list};

/// The longest link taken, in bytes: a body longer than this is a paste, not
/// a link.
pub(crate) const MAX_LEN: usize = 64 * 1024;

/// What a link asks compose to start with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MailtoRequest {
    /// Address lists in compose's display form (`a@x, Name <b@y>`).
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
    /// Fields the link had and compose doesn't use, by name, in order.
    pub left_out: Vec<String>,
}

impl MailtoRequest {
    /// What compose should say about the link, if anything: the blind
    /// copies it adds (#350; they're easy to miss, and a link in a message
    /// is someone else's text, RFC 6068 §7), then what it didn't take.
    pub fn notice(&self) -> Option<String> {
        let bcc = (!self.bcc.is_empty())
            .then(|| format!("This mail link adds blind copies: {}", self.bcc));
        let left_out = (!self.left_out.is_empty()).then(|| {
            format!(
                "Left out of the mail link: its {} fields",
                self.left_out.join(", ")
            )
        });
        let parts: Vec<String> = bcc.into_iter().chain(left_out).collect();
        (!parts.is_empty()).then(|| parts.join(". "))
    }
}

/// Why a link was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailtoError {
    NotMailto,
    TooLong,
    BadEscape,
    NotUtf8,
    /// A control character in this field.
    ControlCharacter(String),
    /// This field's addresses don't parse, and why.
    BadAddress(String, String),
}

impl fmt::Display for MailtoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MailtoError::NotMailto => write!(f, "not a mailto: link"),
            MailtoError::TooLong => write!(f, "the link is over {} KiB", MAX_LEN / 1024),
            MailtoError::BadEscape => write!(f, "the link has a broken % escape"),
            MailtoError::NotUtf8 => write!(f, "the link's text isn't UTF-8"),
            MailtoError::ControlCharacter(field) => {
                write!(f, "the link's {field} has a control character")
            }
            MailtoError::BadAddress(field, why) => write!(f, "the link's {field}: {why}"),
        }
    }
}

impl std::error::Error for MailtoError {}

/// Whether `link` is a `mailto:` link (any case): one a client opens in its
/// own compose instead of handing it to another app.
pub fn is_mailto(link: &str) -> bool {
    link.trim()
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("mailto:"))
}

/// Read a `mailto:` link. Surrounding whitespace is ignored.
pub fn parse(link: &str) -> Result<MailtoRequest, MailtoError> {
    let link = link.trim();
    if link.len() > MAX_LEN {
        return Err(MailtoError::TooLong);
    }
    if !is_mailto(link) {
        return Err(MailtoError::NotMailto);
    }
    let rest = &link[7..];
    let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));

    let mut to = vec![decode(path)?];
    let mut cc = Vec::new();
    let mut bcc = Vec::new();
    let mut subject = None;
    let mut body = None;
    let mut left_out = Vec::new();
    for field in query.split('&').filter(|f| !f.is_empty()) {
        let (name, value) = match field.split_once('=') {
            Some((name, value)) => (decode(name)?.to_ascii_lowercase(), Some(value)),
            None => (decode(field)?.to_ascii_lowercase(), None),
        };
        match (name.as_str(), value) {
            ("to", Some(v)) => to.push(decode(v)?),
            ("cc", Some(v)) => cc.push(decode(v)?),
            ("bcc", Some(v)) => bcc.push(decode(v)?),
            ("subject", Some(v)) if subject.is_none() => subject = Some(decode(v)?),
            ("body", Some(v)) if body.is_none() => body = Some(decode(v)?),
            _ if name.is_empty() || left_out.contains(&name) => {}
            _ => left_out.push(name),
        }
    }

    let subject = subject.unwrap_or_default();
    if subject.chars().any(char::is_control) {
        return Err(MailtoError::ControlCharacter("subject".into()));
    }
    Ok(MailtoRequest {
        to: addresses("to", &to)?,
        cc: addresses("cc", &cc)?,
        bcc: addresses("bcc", &bcc)?,
        subject,
        body: body_text(body.unwrap_or_default())?,
        left_out,
    })
}

/// Join a field's pieces, check them, and write them as compose shows them.
fn addresses(field: &str, pieces: &[String]) -> Result<String, MailtoError> {
    let joined = pieces.join(",");
    if joined.chars().any(char::is_control) {
        return Err(MailtoError::ControlCharacter(field.into()));
    }
    let list =
        parse_address_list(&joined).map_err(|why| MailtoError::BadAddress(field.into(), why))?;
    Ok(list
        .iter()
        .map(|r| format_address(r.name.as_deref(), &r.email))
        .collect::<Vec<_>>()
        .join(", "))
}

/// The body with its line breaks as LF; tabs stay, other controls refuse.
fn body_text(raw: String) -> Result<String, MailtoError> {
    let text = raw.replace("\r\n", "\n").replace('\r', "\n");
    if text
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(MailtoError::ControlCharacter("body".into()));
    }
    Ok(text)
}

/// Percent-decode as UTF-8. `+` stays a plus.
fn decode(raw: &str) -> Result<String, MailtoError> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = bytes.get(at + 1..at + 3).ok_or(MailtoError::BadEscape)?;
            let hex = std::str::from_utf8(hex).map_err(|_| MailtoError::BadEscape)?;
            if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(MailtoError::BadEscape);
            }
            let byte = u8::from_str_radix(hex, 16).map_err(|_| MailtoError::BadEscape)?;
            out.push(byte);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).map_err(|_| MailtoError::NotUtf8)
}

#[cfg(test)]
#[path = "mailto_tests.rs"]
mod tests;
