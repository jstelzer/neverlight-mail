//! Trusted senders (#215): a message from one shows its original in the
//! conversation, without being asked, if its sender check passes.
//!
//! A trust is one exact address and a level; each client keeps its own list
//! per account (`ClientPrefs`, the Mac's UserDefaults). Core decides: first
//! `level_for` (is the sender trusted at all, so the original is worth
//! fetching), then `decide` on the fetched original: its From must be that
//! one address, and the account's own mail server must have recorded a
//! DMARC pass for its domain (`dmarc.rs`; only a known provider's headers
//! can be told from a sender's, `provider.rs`), or the message is asked
//! about as before.

//!
//! What it can't catch: a message written into the account (an import,
//! another client, a shared folder) rather than delivered keeps any header
//! it was given, one in the provider's name too. User docs:
//! `docs/trusted-senders.md`.

mod dmarc;
pub(crate) mod provider;

pub use dmarc::Dmarc;
use serde::{Deserialize, Serialize};

use crate::engine::address::parse_address_list;
use crate::engine::email::Original;

/// What a trusted sender's message shows by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustLevel {
    /// The original, with nothing reaching the network.
    Original,
    /// The original with its remote content, which tells the sender when
    /// it's read.
    OriginalAndRemote,
}

/// One trusted address and its level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedSender {
    /// Lowercased.
    pub address: String,
    pub level: TrustLevel,
}

/// The sender's address in a From display form (`Name <addr>`), lowercased:
/// only when it names exactly one.
pub fn sender_of(from: &str) -> Option<String> {
    let list = parse_address_list(from).ok()?;
    let [one] = list.as_slice() else {
        return None;
    };
    Some(one.email.trim().to_lowercase())
}

/// The level `list` gives a message from `from` (its display form); `None`
/// if it isn't trusted, and nothing need be fetched.
pub fn level_for(list: &[TrustedSender], from: &str) -> Option<TrustLevel> {
    let sender = sender_of(from)?;
    list.iter().find(|t| t.address == sender).map(|t| t.level)
}

/// Trust `address` at `level`, replacing its earlier level.
pub fn trust(list: &mut Vec<TrustedSender>, address: &str, level: TrustLevel) {
    let address = address.trim().to_lowercase();
    list.retain(|t| t.address != address);
    list.push(TrustedSender { address, level });
    list.sort_by(|a, b| a.address.cmp(&b.address));
}

/// Stop trusting `address`.
pub fn untrust(list: &mut Vec<TrustedSender>, address: &str) {
    let address = address.trim().to_lowercase();
    list.retain(|t| t.address != address);
}

/// A list as a client stores it outside `ClientPrefs` (the Mac's
/// UserDefaults): JSON, which `decode` reads back.
pub fn encode(list: &[TrustedSender]) -> String {
    serde_json::to_string(list).unwrap_or_default()
}

/// A list `encode` wrote; anything it can't read is an empty list, so a
/// garbled store trusts no one.
pub fn decode(data: &str) -> Vec<TrustedSender> {
    serde_json::from_str(data).unwrap_or_default()
}

/// What a message from a trusted sender shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// The original, inline, at this level.
    Show(TrustLevel),
    /// The usual text, with the original on request, and why.
    Ask(Untrusted),
}

/// Why a trusted sender's message isn't shown as its original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Untrusted {
    /// The message names no sender, or several.
    NotOneSender,
    /// Its server recorded no DMARC result.
    Unchecked,
    /// DMARC gave this result, not `pass`.
    Failed(String),
    /// DMARC passed for another domain than the From's, or didn't say which.
    OtherDomain,
    /// The account's mail server isn't one whose sender check can be told
    /// from a sender's own claims.
    UnknownServer,
}

impl Untrusted {
    /// For the banner: why this message isn't shown as its original.
    pub fn message(&self) -> String {
        let why = match self {
            Self::NotOneSender => "it doesn't name one sender".to_string(),
            Self::Unchecked => "your mail server didn't check who sent it".to_string(),
            Self::Failed(result) => format!("its sender check (DMARC) gave \"{result}\""),
            Self::OtherDomain => "its sender check passed for another domain".to_string(),
            Self::UnknownServer => {
                "Neverlight Mail can't tell your mail server's sender check from one a sender wrote"
                    .to_string()
            }
        };
        format!("Not shown as the original, though you trust the sender: {why}")
    }
}

/// Decide for a fetched original whose sender `list` trusts at `level`.
/// `None` if `list` doesn't trust the original's sender.
pub fn decide(list: &[TrustedSender], original: &Original) -> Option<Decision> {
    let [sender] = original.from.as_slice() else {
        // Trusted by its list display, but the server's From isn't one address.
        return list
            .iter()
            .any(|t| original.from.contains(&t.address))
            .then_some(Decision::Ask(Untrusted::NotOneSender));
    };
    let level = list.iter().find(|t| &t.address == sender)?.level;
    let domain = sender.rsplit_once('@').map(|(_, d)| d);
    Some(match &original.dmarc {
        Dmarc::Pass { domain: passed } if Some(passed.as_str()) == domain => Decision::Show(level),
        Dmarc::Pass { .. } | Dmarc::PassUnnamed => Decision::Ask(Untrusted::OtherDomain),
        Dmarc::Result(result) => Decision::Ask(Untrusted::Failed(result.clone())),
        Dmarc::Missing => Decision::Ask(Untrusted::Unchecked),
        Dmarc::UnknownServer => Decision::Ask(Untrusted::UnknownServer),
    })
}

#[cfg(test)]
#[path = "trust_tests.rs"]
mod tests;
