//! The vacation response (RFC 8621 §8): the account's automatic reply,
//! on or off, for a time window, with a subject and a plain-text body.
//!
//! A server that offers it lists `urn:ietf:params:jmap:vacationresponse` in
//! an account's capabilities (`JmapSession::vacation_account`); Fastmail does
//! for a browser sign-in, not for an API token (#176). Each account has one,
//! id `singleton`: it's read and changed, never created or destroyed.

use jiff::Timestamp;
use serde_json::{Value, json};

use crate::engine::client::{JmapClient, MethodCall};
use crate::engine::error::{JmapError, check_set};

pub(crate) const CAP_VACATION: &str = "urn:ietf:params:jmap:vacationresponse";

/// The account's vacation response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VacationResponse {
    pub reply: AutoReply,
    /// Replies to mail arriving at or after this; `None`: from now.
    pub from: Option<Timestamp>,
    /// Replies to mail arriving before this; `None`: until turned off.
    pub until: Option<Timestamp>,
    /// `None` leaves the subject to the server (usually "Auto: " and the
    /// original's).
    pub subject: Option<String>,
    /// The reply's text. Set from an HTML-only reply (another client's),
    /// its HTML as plain text; saving sends text only, and the server makes
    /// any HTML from it.
    pub text: String,
}

/// Whether the account replies automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoReply {
    On,
    Off,
}

/// What a vacation response does at a given moment: what a frontend shows
/// while one is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Off,
    /// On, starting later.
    Scheduled {
        from: Timestamp,
        until: Option<Timestamp>,
    },
    /// Replying now; `until` it ends, if it does.
    Replying {
        until: Option<Timestamp>,
    },
    /// On, but its window has passed: it replies to nothing.
    Ended,
}

#[derive(Debug, thiserror::Error)]
pub enum VacationError {
    #[error("The auto-reply has to end after it starts")]
    EndsBeforeStart,
    #[error("This account's server doesn't offer an auto-reply")]
    NotOffered,
    #[error(transparent)]
    Server(#[from] JmapError),
}

impl VacationResponse {
    /// What it does at `now`. The window is `from` inclusive to `until`
    /// exclusive (RFC 8621 §8.1).
    pub fn effect(&self, now: Timestamp) -> Effect {
        if self.reply == AutoReply::Off {
            return Effect::Off;
        }
        if self.until.is_some_and(|until| until <= now) {
            return Effect::Ended;
        }
        match self.from {
            Some(from) if from > now => Effect::Scheduled {
                from,
                until: self.until,
            },
            _ => Effect::Replying { until: self.until },
        }
    }

    /// Refuse a window that ends before (or as) it starts.
    pub fn check(&self) -> Result<(), VacationError> {
        match (self.from, self.until) {
            (Some(from), Some(until)) if until <= from => Err(VacationError::EndsBeforeStart),
            _ => Ok(()),
        }
    }
}

/// The account's vacation response; `None` if its server doesn't offer one
/// (nothing is sent then).
pub async fn get(client: &JmapClient) -> Result<Option<VacationResponse>, JmapError> {
    let Some(account) = client.vacation_account() else {
        return Ok(None);
    };
    let call = MethodCall(
        "VacationResponse/get".into(),
        json!({ "accountId": account, "ids": ["singleton"] }),
        "v0".into(),
    );
    let resp = client.call_with(&[CAP_VACATION], vec![call]).await?;
    let item = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "v0")
        .and_then(|mc| mc.1.get("list"))
        .and_then(Value::as_array)
        .and_then(|list| list.first())
        .ok_or_else(|| JmapError::Protocol("VacationResponse/get returned no singleton".into()))?;
    parse(item).map(Some)
}

/// Save `vacation` as the account's vacation response, after `check`.
pub async fn set(client: &JmapClient, vacation: &VacationResponse) -> Result<(), VacationError> {
    vacation.check()?;
    let account = client.vacation_account().ok_or(VacationError::NotOffered)?;
    let call = MethodCall(
        "VacationResponse/set".into(),
        json!({
            "accountId": account,
            "update": { "singleton": patch(vacation) },
        }),
        "v0".into(),
    );
    let resp = client.call_with(&[CAP_VACATION], vec![call]).await?;
    let answer = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "v0")
        .ok_or_else(|| JmapError::Protocol("No VacationResponse/set response".into()))?;
    check_set(&answer.1, "VacationResponse/set")?;
    Ok(())
}

/// Every property, so the server keeps nothing from before but what it
/// makes itself (an HTML body from the text).
fn patch(vacation: &VacationResponse) -> Value {
    json!({
        "isEnabled": vacation.reply == AutoReply::On,
        "fromDate": vacation.from.map(utc_date),
        "toDate": vacation.until.map(utc_date),
        "subject": vacation.subject,
        "textBody": vacation.text,
        "htmlBody": null,
    })
}

fn parse(item: &Value) -> Result<VacationResponse, JmapError> {
    let text = |name: &str| item.get(name).and_then(Value::as_str);
    let date = |name: &str| -> Result<Option<Timestamp>, JmapError> {
        text(name)
            .map(|s| {
                s.parse::<Timestamp>()
                    .map_err(|e| JmapError::Protocol(format!("VacationResponse {name} {s:?}: {e}")))
            })
            .transpose()
    };
    let body = match (text("textBody"), text("htmlBody")) {
        (Some(plain), _) => plain.to_owned(),
        (None, Some(html)) => neverlight_mail_html_safe_md::render_email_plain(None, Some(html)),
        (None, None) => String::new(),
    };
    Ok(VacationResponse {
        reply: match item.get("isEnabled").and_then(Value::as_bool) {
            Some(true) => AutoReply::On,
            _ => AutoReply::Off,
        },
        from: date("fromDate")?,
        until: date("toDate")?,
        subject: text("subject").map(str::to_owned),
        text: body,
    })
}

/// RFC 8620 §1.4 UTCDate: `Z`, whole seconds.
fn utc_date(t: Timestamp) -> String {
    t.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

#[cfg(test)]
#[path = "vacation_tests.rs"]
mod tests;
