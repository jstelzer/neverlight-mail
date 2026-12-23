//! Which app's config and credentials this process uses (#377). The TUI and
//! the desktop app (COSMIC or the Mac app) share nothing: each has its own
//! config directory (accounts, choices, vault, lock files) and its own
//! keyring entries, so what one does to an account means nothing to the
//! other. Their databases are apart too, by name (`CacheHandle::open`).

use std::path::PathBuf;
use std::sync::OnceLock;

use super::file::{atomic_write, private_dir};
use crate::engine::vault::{VAULT, Vault};

/// Whose files and keyring entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Home {
    /// COSMIC, and the macOS and iOS app. Never two on one machine.
    Desktop,
    Tui,
}

impl Home {
    /// The config directory's name, and the keyring service's.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Desktop => "neverlight-mail",
            Self::Tui => "neverlight-mail-tui",
        }
    }

    pub(super) fn config_dir(self) -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(self.name())
    }
}

/// Set once, before anything reads it; the desktop's if nothing did.
static CURRENT: OnceLock<Home> = OnceLock::new();

pub(crate) fn current() -> Home {
    *CURRENT.get_or_init(|| Home::Desktop)
}

/// Where every app's databases are, each under its own name.
pub(crate) fn databases_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("neverlight-mail")
}

/// The files only the TUI ever used, from when it shared the desktop's
/// directory.
pub(super) const TUI_CHOICES: [&str; 2] = ["tui.json", "view.json"];

/// Make this process the TUI: first of all, before anything reads the
/// config or a credential. Its vault and choices move out of the directory
/// it used to share, if they're still there; its accounts follow with
/// `adopt_desktop_accounts`, once the vault is open.
pub fn use_tui_home() -> Result<(), String> {
    if *CURRENT.get_or_init(|| Home::Tui) != Home::Tui {
        return Err("the config was read before the TUI chose its own".into());
    }
    take_tui_files(&Vault::at(Home::Desktop.config_dir()), &VAULT)
}

/// Move the vault (a refresh token must not be in two places) and copy the
/// choices, leaving alone what `to` already has.
pub(super) fn take_tui_files(from: &Vault, to: &Vault) -> Result<(), String> {
    private_dir(to.dir()).map_err(|e| format!("create the TUI's config directory: {e}"))?;
    from.move_to(to)
        .map_err(|e| format!("Couldn't move the vault to the TUI's own directory: {e}"))?;
    for name in TUI_CHOICES {
        let (old, new) = (from.dir().join(name), to.dir().join(name));
        if new.exists() || !old.exists() {
            continue;
        }
        let copied = std::fs::read(&old)
            .map_err(|e| e.to_string())
            .and_then(|data| atomic_write(&new, &data));
        if let Err(e) = copied {
            log::warn!("Couldn't copy {name}; its choices are the defaults: {e}");
        }
    }
    Ok(())
}
