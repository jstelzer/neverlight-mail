//! The vacation response (RFC 8621 §8): the account's automatic reply,
//! on or off, for a time window, with a subject and a plain-text body.
//!
//! A server that offers it lists `urn:ietf:params:jmap:vacationresponse` in
//! an account's capabilities (`CapabilityAccounts`); Fastmail does
//! for a browser sign-in, not for an API token (#176). Each account has one,
//! id `singleton`: it's read and changed, never created or destroyed.

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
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

/// What a vacation response does at a given moment (`summary` puts it in
/// words).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Effect {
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
    pub(crate) fn effect(&self, now: Timestamp) -> Effect {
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

    /// What it does now, in a few words for a frontend's notice; `None`
    /// while it's off. Days are local.
    pub fn summary(&self) -> Option<String> {
        summary_at(self.effect(Timestamp::now()), &TimeZone::system())
    }

    /// Refuse a window that ends before (or as) it starts.
    pub fn check(&self) -> Result<(), VacationError> {
        match (self.from, self.until) {
            (Some(from), Some(until)) if until <= from => Err(VacationError::EndsBeforeStart),
            _ => Ok(()),
        }
    }
}

fn summary_at(effect: Effect, tz: &TimeZone) -> Option<String> {
    Some(match effect {
        Effect::Off => return None,
        Effect::Replying { until: None } => "replying".into(),
        Effect::Replying { until: Some(t) } => format!("replying until {}", day_of(t, tz)),
        Effect::Scheduled { from, .. } => format!("replying from {}", day_of(from, tz)),
        Effect::Ended => "on, but its dates have passed".into(),
    })
}

/// A vacation response as a frontend's form edits it: its dates as local
/// days, `YYYY-MM-DD` (the first day away, and the day back, when replies
/// stop), blank for none; a blank subject leaves it to the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VacationForm {
    pub reply: AutoReply,
    pub from: String,
    pub back: String,
    pub subject: String,
    pub text: String,
}

impl VacationForm {
    pub fn new(vacation: &VacationResponse) -> Self {
        Self::new_in(vacation, &TimeZone::system())
    }

    /// The response the form says, starting from `was` (what it was opened
    /// on): a day left as it was keeps its time. A day that isn't one says
    /// which.
    pub fn response(&self, was: &VacationResponse) -> Result<VacationResponse, BadDay> {
        self.response_in(was, &TimeZone::system())
    }

    fn new_in(vacation: &VacationResponse, tz: &TimeZone) -> Self {
        let day = |t: Option<Timestamp>| t.map(|t| day_of(t, tz)).unwrap_or_default();
        VacationForm {
            reply: vacation.reply,
            from: day(vacation.from),
            back: day(vacation.until),
            subject: vacation.subject.clone().unwrap_or_default(),
            text: vacation.text.clone(),
        }
    }

    fn response_in(
        &self,
        was: &VacationResponse,
        tz: &TimeZone,
    ) -> Result<VacationResponse, BadDay> {
        Ok(VacationResponse {
            reply: self.reply,
            from: parse_day(&self.from, tz, was.from)?,
            until: parse_day(&self.back, tz, was.until)?,
            subject: Some(self.subject.trim())
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            text: self.text.clone(),
        })
    }
}

/// A day as the frontends show and take it in a vacation response's dates:
/// `YYYY-MM-DD` in `tz`.
fn day_of(t: Timestamp, tz: &TimeZone) -> String {
    tz.to_datetime(t).date().to_string()
}

/// A typed day: the start of `YYYY-MM-DD` in `tz` (the first day away, or
/// the day back: the reply stops as that day starts); blank is `None`. Text
/// that is still `was`'s day keeps `was` itself, so a time set elsewhere
/// (not midnight) survives a save that didn't touch it.
fn parse_day(
    input: &str,
    tz: &TimeZone,
    was: Option<Timestamp>,
) -> Result<Option<Timestamp>, BadDay> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }
    if let Some(was) = was.filter(|&w| day_of(w, tz) == input) {
        return Ok(Some(was));
    }
    let date: Date = input.parse().map_err(|_| BadDay(input.to_owned()))?;
    tz.to_timestamp(date.into())
        .map(Some)
        .map_err(|_| BadDay(input.to_owned()))
}

/// Text that isn't a `YYYY-MM-DD` day.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("\"{0}\" isn't a date (YYYY-MM-DD)")]
pub struct BadDay(pub String);

/// The account's vacation response; `None` if its server doesn't offer one
/// (nothing is sent then).
pub async fn get(client: &JmapClient) -> Result<Option<VacationResponse>, JmapError> {
    let Some(account) = client.capability_accounts().vacation else {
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
    let account = client
        .capability_accounts()
        .vacation
        .ok_or(VacationError::NotOffered)?;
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
