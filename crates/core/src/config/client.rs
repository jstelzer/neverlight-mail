//! A client's own choices (#325): one file per client, read and written
//! only by that client. COSMIC and the TUI on one machine each keep their
//! own, so a choice in one never changes the other. (macOS/iOS keep theirs
//! in UserDefaults.)

use serde::{Deserialize, Serialize};
use std::fs;

use super::file::{atomic_write, config_dir};
use crate::engine::policy::{MarkRead, Notify};

/// Which client's file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Client {
    Cosmic,
    Tui,
}

impl Client {
    fn file(self) -> &'static str {
        match self {
            Self::Cosmic => "cosmic.json",
            Self::Tui => "tui.json",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientPrefs {
    /// When an opened conversation is marked read.
    #[serde(default)]
    pub mark_read: MarkRead,
    /// Whether new mail is announced (#329).
    #[serde(default)]
    pub notify: Notify,
}

impl ClientPrefs {
    /// `client`'s choices; the defaults when there's no file or it can't be
    /// read. A field this version doesn't know is ignored, one it misses is
    /// its default, and so is a value it doesn't know.
    pub fn load(client: Client) -> Self {
        fs::read_to_string(config_dir().join(client.file()))
            .ok()
            .map(|data| Self::parse(&data))
            .unwrap_or_default()
    }

    fn parse(data: &str) -> Self {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(data) else {
            return Self::default();
        };
        Self {
            mark_read: value
                .get("mark_read")
                .and_then(|v| v.as_str())
                .map(MarkRead::from_key)
                .unwrap_or_default(),
            notify: value
                .get("notify")
                .and_then(|v| Notify::deserialize(v).ok())
                .unwrap_or_default(),
        }
    }

    /// Save `client`'s choices, replacing its file whole.
    pub fn save(&self, client: Client) -> Result<(), String> {
        let data = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        atomic_write(&config_dir().join(client.file()), data.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_client_has_its_own_file() {
        assert_ne!(Client::Cosmic.file(), Client::Tui.file());
    }

    #[test]
    fn the_file_names_the_choice_and_reads_back() {
        let prefs = ClientPrefs {
            mark_read: MarkRead::Never,
            notify: Notify::On,
        };
        let data = serde_json::to_string(&prefs).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&data).unwrap(),
            serde_json::json!({ "mark_read": "never", "notify": "on" })
        );
        assert_eq!(ClientPrefs::parse(&data), prefs);
    }

    #[test]
    fn a_missing_unknown_or_garbled_value_is_the_default() {
        assert_eq!(ClientPrefs::parse("{}").mark_read, MarkRead::After5s);
        assert_eq!(
            ClientPrefs::parse(r#"{"mark_read":"30s","later":1}"#).mark_read,
            MarkRead::After5s
        );
        assert_eq!(ClientPrefs::parse("not json").mark_read, MarkRead::After5s);
        for data in ["{}", r#"{"notify":"loud"}"#, "not json"] {
            assert_eq!(ClientPrefs::parse(data).notify, Notify::Off);
        }
    }
}
