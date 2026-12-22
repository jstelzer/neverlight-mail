//! Push to a device that isn't connected (RFC 8620 §7.2, #311): a
//! `PushSubscription` the server POSTs to, here the APNs relay's endpoint
//! for this install. Notices are encrypted to the install's key (RFC 8291),
//! so the relay forwards bytes it can't read.
//!
//! A subscription belongs to the credentials, not to an account: one per
//! install per sign-in, found again by the install's `deviceClientId`. It's
//! for new mail only (`EmailDelivery`): Fastmail then pushes once per
//! delivered message and never for flags, reads or moves.
//!
//! Core keeps no state for it. The frontend keeps the install's keys, its
//! endpoint, and the id of the subscription it last verified; [`subscribe`]
//! keeps a subscription only if it's that one, at that endpoint, and makes
//! a new one otherwise. The server's verification code arrives as an
//! encrypted push (§7.2.2), which only the device can read: the frontend
//! passes it to [`verify`].

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use crate::engine::client::{JmapClient, MethodCall};
use crate::engine::error::{JmapError, check_set, response};

/// What a subscription is pushed for: new mail.
pub(crate) const TYPES: &[&str] = &["EmailDelivery"];

/// A subscription that expires (Stalwart: 7 days; Fastmail: never) is
/// extended once it has less than this left.
pub(crate) const RENEW_WITHIN: SignedDuration = SignedDuration::from_hours(48);

/// How far an extension asks for. The server may give less (§7.2).
pub(crate) const RENEW_FOR: SignedDuration = SignedDuration::from_hours(7 * 24);

/// Where this install's pushes go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushTarget {
    /// The install's own id, the same in every subscription it makes
    /// (`deviceClientId`); a subscription with another is left alone.
    pub device_client_id: String,
    /// The relay's endpoint for this device.
    pub url: String,
    /// The install's public key (`p256dh`): the uncompressed P-256 point,
    /// base64url.
    pub p256dh: String,
    /// The install's auth secret: 16 bytes, base64url.
    pub auth: String,
}

/// The subscription [`subscribe`] left in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subscribed {
    /// The one the frontend verified, kept (extended if it was expiring).
    Verified { id: String },
    /// A new one: the server pushes its verification code, and nothing else
    /// until [`verify`] sends that code back.
    AwaitsVerification { id: String },
}

/// One of our subscriptions, as the server lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Existing {
    id: String,
    url: String,
    expires: Option<Timestamp>,
}

/// What one `/set` does to our subscriptions.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Plan {
    keep: Option<Existing>,
    destroy: Vec<String>,
    extend_to: Option<Timestamp>,
}

/// Keep the subscription `verified` names if it's `target`'s, at
/// `target.url`, and destroy every other one with `target`'s
/// `deviceClientId` (a stale endpoint, an unverified leftover); with none to
/// keep, create one. A server without push answers with a method error
/// (`unknownMethod`: open-source Cyrus); the frontend falls back to polling.
pub async fn subscribe(
    client: &JmapClient,
    target: &PushTarget,
    verified: Option<&str>,
) -> Result<Subscribed, JmapError> {
    subscribe_at(client, target, verified, Timestamp::now()).await
}

/// [`subscribe`] at `now`.
pub(crate) async fn subscribe_at(
    client: &JmapClient,
    target: &PushTarget,
    verified: Option<&str>,
    now: Timestamp,
) -> Result<Subscribed, JmapError> {
    let plan = plan(ours(client, target).await?, target, verified, now);
    let mut args = json!({ "destroy": plan.destroy });
    if let Some(keep) = &plan.keep {
        if let Some(until) = plan.extend_to {
            args["update"] = json!({ keep.id.as_str(): { "expires": utc_date(until) } });
        }
    } else {
        args["create"] = json!({ "new": {
            "deviceClientId": target.device_client_id,
            "url": target.url,
            "keys": { "p256dh": target.p256dh, "auth": target.auth },
            "types": TYPES,
        } });
    }
    let set = set(client, args).await?;
    if let Some(keep) = plan.keep {
        return Ok(Subscribed::Verified { id: keep.id });
    }
    let id = set
        .pointer("/created/new/id")
        .and_then(Value::as_str)
        .ok_or_else(|| JmapError::Protocol("PushSubscription/set created no id".into()))?;
    Ok(Subscribed::AwaitsVerification { id: id.to_owned() })
}

/// Send back the verification code the server pushed for subscription `id`.
pub async fn verify(client: &JmapClient, id: &str, code: &str) -> Result<(), JmapError> {
    set(
        client,
        json!({ "update": { id: { "verificationCode": code } } }),
    )
    .await
    .map(drop)
}

/// Destroy every subscription with `device_client_id`: push turned off, or
/// the account signed out or removed. Returns how many there were.
pub async fn unsubscribe(client: &JmapClient, device_client_id: &str) -> Result<usize, JmapError> {
    let ids: Vec<String> = list(client)
        .await?
        .into_iter()
        .filter(|s| s.0 == device_client_id)
        .map(|s| s.1.id)
        .collect();
    if ids.is_empty() {
        return Ok(0);
    }
    set(client, json!({ "destroy": ids })).await?;
    Ok(ids.len())
}

/// A subscription the credentials have, as a device's diagnostics list it
/// (#366). Only this credential's: a subscription belongs to the credential
/// that made it (RFC 8620 §7.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    /// The install that made it (ours: `PushTarget::device_client_id`).
    pub device_client_id: String,
    /// Where it pushes: the endpoint's host only, "" when the server
    /// doesn't say. The rest of the URL is a capability.
    pub host: String,
    pub expires: Option<Timestamp>,
    /// What it's pushed for; `None`: every type.
    pub types: Option<Vec<String>>,
}

/// Every subscription these credentials have, any install's.
pub async fn listed(client: &JmapClient) -> Result<Vec<Listed>, JmapError> {
    get(client).await?.iter().map(parse_listed).collect()
}

/// Destroy one subscription, whichever install made it.
pub async fn destroy(client: &JmapClient, id: &str) -> Result<(), JmapError> {
    set(client, json!({ "destroy": [id] })).await.map(drop)
}

fn parse_listed(item: &Value) -> Result<Listed, JmapError> {
    let (device_client_id, existing) = parse(item)?;
    let types = item.get("types").and_then(Value::as_array).map(|types| {
        types
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    });
    Ok(Listed {
        id: existing.id,
        device_client_id,
        host: host_of(&existing.url).to_owned(),
        expires: existing.expires,
        types,
    })
}

/// `https://user@host:port/path?q` → `host:port`; "" for no URL.
fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host)
}

fn plan(ours: Vec<Existing>, target: &PushTarget, verified: Option<&str>, now: Timestamp) -> Plan {
    let (keep, others): (Vec<Existing>, Vec<Existing>) = ours
        .into_iter()
        .partition(|s| Some(s.id.as_str()) == verified && s.url == target.url);
    let keep = keep.into_iter().next();
    let extend_to = keep
        .as_ref()
        .and_then(|k| k.expires)
        .filter(|&expires| expires.duration_since(now) < RENEW_WITHIN)
        .map(|_| now + RENEW_FOR);
    Plan {
        keep,
        destroy: others.into_iter().map(|s| s.id).collect(),
        extend_to,
    }
}

/// The subscriptions with `target`'s `deviceClientId`.
async fn ours(client: &JmapClient, target: &PushTarget) -> Result<Vec<Existing>, JmapError> {
    Ok(list(client)
        .await?
        .into_iter()
        .filter(|s| s.0 == target.device_client_id)
        .map(|s| s.1)
        .collect())
}

/// Every subscription the credentials have, with its `deviceClientId`.
async fn list(client: &JmapClient) -> Result<Vec<(String, Existing)>, JmapError> {
    get(client).await?.iter().map(parse).collect()
}

async fn get(client: &JmapClient) -> Result<Vec<Value>, JmapError> {
    let call = MethodCall("PushSubscription/get".into(), json!({}), "g".into());
    let resp = client.call(vec![call]).await?;
    response(&resp, "g", "PushSubscription/get")?
        .get("list")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| JmapError::Protocol("PushSubscription/get returned no list".into()))
}

fn parse(item: &Value) -> Result<(String, Existing), JmapError> {
    let text = |name: &str| item.get(name).and_then(Value::as_str);
    let id =
        text("id").ok_or_else(|| JmapError::Protocol("A PushSubscription has no id".into()))?;
    let expires = text("expires")
        .map(|s| {
            s.parse::<Timestamp>()
                .map_err(|e| JmapError::Protocol(format!("PushSubscription expires {s:?}: {e}")))
        })
        .transpose()?;
    Ok((
        text("deviceClientId").unwrap_or_default().to_owned(),
        Existing {
            id: id.to_owned(),
            url: text("url").unwrap_or_default().to_owned(),
            expires,
        },
    ))
}

/// `PushSubscription/set` with `args`; a refused change is the error.
async fn set(client: &JmapClient, args: Value) -> Result<Value, JmapError> {
    let call = MethodCall("PushSubscription/set".into(), args, "s".into());
    let resp = client.call(vec![call]).await?;
    let answer = response(&resp, "s", "PushSubscription/set")?;
    check_set(answer, "PushSubscription/set")?;
    Ok(answer.clone())
}

/// RFC 8620 §1.4 UTCDate: `Z`, whole seconds.
fn utc_date(t: Timestamp) -> String {
    t.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

#[cfg(test)]
#[path = "push_subscription_tests.rs"]
mod tests;
