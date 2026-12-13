//! Persisted view choices.

use serde::{Deserialize, Serialize};
use std::fs;

use super::file::{atomic_write, config_dir};

/// Where a client that can show a message's original HTML in two places
/// shows it by default (the TUI, #36: a window, or an image in the
/// terminal). Each place has its own action too; this picks the main one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OriginalPlace {
    #[default]
    Window,
    Inline,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewConfig {
    #[serde(default)]
    pub original: OriginalPlace,
}

impl ViewConfig {
    const FILE: &str = "view.json";

    /// The saved choices; the defaults when there are none, or they can't
    /// be read.
    pub fn load() -> Self {
        fs::read_to_string(config_dir().join(Self::FILE))
            .ok()
            .and_then(|data| serde_json::from_str(&data).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let data = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        atomic_write(&config_dir().join(Self::FILE), data.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_names_the_place() {
        let inline = ViewConfig {
            original: OriginalPlace::Inline,
        };
        assert_eq!(
            serde_json::to_value(&inline).unwrap(),
            serde_json::json!({ "original": "inline" })
        );
        let read: ViewConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(read.original, OriginalPlace::Window);
    }
}
