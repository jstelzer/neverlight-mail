//! Trusted senders (#215, core `trust`): `t` opens a list of an account's
//! trusted addresses (the open conversation's, else the active one's), with
//! the newest message's sender on top if it isn't listed; Enter steps the
//! selected one through ask each time, the original, the original with
//! remote content, and saves (`tui.json`, by account).
//!
//! A trusted sender's newest message is shown inline by itself, where this
//! terminal shows the original inline (original/): the session fetches it
//! and core decides, so it shows only if the account's mail server checked
//! who sent it; otherwise the status line says why. Esc on it shows the
//! text, and it isn't shown by itself again until a trust changes or
//! another message is the newest.

use crossterm::event::KeyCode;
use neverlight_mail_core::config::{Client, OriginalPlace};
use neverlight_mail_core::trust::{self, TrustLevel};

use super::original::{Origin, Wanted};
use super::{App, AppEvent};

/// The panel's keys, shown in its title.
pub const TRUST_KEYS: &str = "↑↓ · Enter changes · Esc close";

#[derive(Debug, Default)]
pub struct Trusted {
    /// `t`'s list, while open.
    pub panel: Option<TrustPanel>,
    /// The message last shown, or tried, by itself.
    tried: Option<String>,
}

#[derive(Debug)]
pub struct TrustPanel {
    pub account_id: String,
    /// The account's label.
    pub account: String,
    /// Each address and its level; `None` asks each time. One set back to
    /// that stays listed while the panel is open.
    pub rows: Vec<(String, Option<TrustLevel>)>,
    pub selected: usize,
}

pub fn level_label(level: Option<TrustLevel>) -> &'static str {
    match level {
        None => "Ask each time",
        Some(TrustLevel::Original) => "Always show the original",
        Some(TrustLevel::OriginalAndRemote) => "Always show it with remote content",
    }
}

fn next(level: Option<TrustLevel>) -> Option<TrustLevel> {
    match level {
        None => Some(TrustLevel::Original),
        Some(TrustLevel::Original) => Some(TrustLevel::OriginalAndRemote),
        Some(TrustLevel::OriginalAndRemote) => None,
    }
}

impl App {
    /// `t`: the list.
    pub(super) fn open_trust_panel(&mut self) {
        let newest = self.conversation.last().map(|e| e.summary.clone());
        let account_id = newest
            .as_ref()
            .map_or_else(|| self.active().config.id.clone(), |s| s.account_id.clone());
        let account = self.account_idx_by_id(&account_id).map_or_else(
            || account_id.clone(),
            |i| self.accounts[i].config.label.clone(),
        );
        let mut rows: Vec<_> = self
            .prefs
            .trusted_senders
            .get(&account_id)
            .into_iter()
            .flatten()
            .map(|t| (t.address.clone(), Some(t.level)))
            .collect();
        let mut selected = 0;
        if let Some(sender) = newest.and_then(|s| trust::sender_of(&s.from)) {
            match rows.iter().position(|(address, _)| *address == sender) {
                Some(at) => selected = at,
                None => rows.insert(0, (sender, None)),
            }
        }
        self.trusted.panel = Some(TrustPanel {
            account_id,
            account,
            rows,
            selected,
        });
    }

    pub(super) fn handle_trust_key(&mut self, code: KeyCode) -> AppEvent {
        let Some(panel) = self.trusted.panel.as_mut() else {
            return AppEvent::Continue;
        };
        let last = panel.rows.len().saturating_sub(1);
        match code {
            KeyCode::Esc | KeyCode::Char('t' | 'q') => self.trusted.panel = None,
            KeyCode::Down | KeyCode::Char('j') => panel.selected = (panel.selected + 1).min(last),
            KeyCode::Up | KeyCode::Char('k') => panel.selected = panel.selected.saturating_sub(1),
            KeyCode::Enter | KeyCode::Char(' ') => {
                let Some((address, level)) = self.step_selected() else {
                    return AppEvent::Continue;
                };
                let label = level_label(level);
                self.status = match self.prefs.save(Client::Tui) {
                    Ok(()) => format!("{address}: {label}"),
                    Err(e) => format!("{address}: {label} (not saved: {e})"),
                };
            }
            _ => {}
        }
        AppEvent::Continue
    }

    /// Step the selected address to its next level, in the account's list,
    /// and show the open conversation again under it. Not saved.
    pub(super) fn step_selected(&mut self) -> Option<(String, Option<TrustLevel>)> {
        let panel = self.trusted.panel.as_mut()?;
        let row = panel.rows.get_mut(panel.selected)?;
        row.1 = next(row.1);
        let (address, level) = row.clone();
        let account_id = panel.account_id.clone();
        let list = self
            .prefs
            .trusted_senders
            .entry(account_id.clone())
            .or_default();
        match level {
            Some(level) => trust::trust(list, &address, level),
            None => trust::untrust(list, &address),
        }
        if list.is_empty() {
            self.prefs.trusted_senders.remove(&account_id);
        }
        // Shown under the old trust: close it, and decide again.
        self.trusted.tried = None;
        if self
            .original
            .as_ref()
            .is_some_and(|v| v.origin == Origin::Trusted)
        {
            self.close_original();
        }
        self.show_trusted();
        Some((address, level))
    }

    /// After a conversation is shown: its newest message by itself, if
    /// its sender is trusted. One shown by itself for an earlier message
    /// closes; one asked for (`O`) stays.
    pub(super) fn show_trusted(&mut self) {
        let Some(newest) = self.conversation.last().map(|e| e.summary.clone()) else {
            return;
        };
        match self.original.as_ref() {
            Some(view) if view.email_id == newest.email_id => return,
            Some(view) if view.origin == Origin::Asked => return,
            Some(_) => self.close_original(),
            None => {}
        }
        if self.trusted.tried.as_deref() == Some(newest.email_id.as_str()) {
            return;
        }
        let Some(list) = self.prefs.trusted_senders.get(&newest.account_id) else {
            return;
        };
        if trust::level_for(list, &newest.from).is_none() {
            return;
        }
        let list = list.clone();
        self.trusted.tried = Some(newest.email_id);
        if !self.inline_offered() {
            self.status =
                "A trusted sender: O shows the original (this terminal can't show it inline)"
                    .into();
            return;
        }
        self.start_original(Wanted::Only(OriginalPlace::Inline), Some(list));
    }
}

#[cfg(test)]
#[path = "trusted_tests.rs"]
mod tests;
