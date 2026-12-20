//! When an opened conversation is marked read (#325).
//!
//! Each client keeps the choice itself (macOS/iOS in UserDefaults, COSMIC
//! and the TUI each in their own file): a preference of that client, never
//! shared with another, even on one machine. What's shared is here: the
//! choices, their order, the default, and what each means. The timer is
//! each client's own.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// How long after a conversation with unread mail is opened it's marked
/// read, if it's still open. Marking it unread by hand, or opening another,
/// cancels the wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MarkRead {
    #[serde(rename = "immediately")]
    Immediately,
    #[serde(rename = "2s")]
    After2s,
    #[default]
    #[serde(rename = "5s")]
    After5s,
    #[serde(rename = "10s")]
    After10s,
    /// Only by hand.
    #[serde(rename = "never")]
    Never,
}

impl MarkRead {
    /// Every choice, in the order a setting lists them.
    pub const ALL: [MarkRead; 5] = [
        Self::Immediately,
        Self::After2s,
        Self::After5s,
        Self::After10s,
        Self::Never,
    ];

    /// The wait before marking it read; `None` for never.
    pub fn delay(self) -> Option<Duration> {
        match self {
            Self::Immediately => Some(Duration::ZERO),
            Self::After2s => Some(Duration::from_secs(2)),
            Self::After5s => Some(Duration::from_secs(5)),
            Self::After10s => Some(Duration::from_secs(10)),
            Self::Never => None,
        }
    }

    /// What a setting shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::Immediately => "Immediately",
            Self::After2s => "After 2 seconds",
            Self::After5s => "After 5 seconds",
            Self::After10s => "After 10 seconds",
            Self::Never => "Never (only by hand)",
        }
    }

    /// The name it's stored under: the same in every client's store.
    pub fn key(self) -> &'static str {
        match self {
            Self::Immediately => "immediately",
            Self::After2s => "2s",
            Self::After5s => "5s",
            Self::After10s => "10s",
            Self::Never => "never",
        }
    }

    /// A stored name read back; the default for one this version doesn't
    /// know (a newer client's, or none).
    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|choice| choice.key() == key)
            .unwrap_or_default()
    }

    /// The next choice, wrapping from the last to the first: for a key that
    /// steps through them.
    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|c| *c == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }
}

#[cfg(test)]
#[path = "mark_read_tests.rs"]
mod tests;
