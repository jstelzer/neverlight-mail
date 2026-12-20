//! `m`: move the selected conversation to any folder of its account (#334).
//! Typing filters the folders, ↑↓ pick, Enter moves, Esc closes.

use crossterm::event::KeyCode;
use neverlight_mail_core::models::{Folder, ThreadSummary};
use neverlight_mail_core::rights::Right;

use super::{App, AppEvent};

/// The picker's keys, shown in its title.
pub const MOVE_KEYS: &str = "type to filter · ↑↓ · Enter move · Esc close";

/// A folder the conversation can move to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    pub mailbox_id: String,
    /// With its parents ("Work/Plans"): names alone can repeat.
    pub path: String,
}

#[derive(Debug)]
pub struct MovePicker {
    /// What moves: the row selected when it opened, whatever a refresh
    /// selects since.
    pub thread: ThreadSummary,
    /// As they were when it opened, so the one picked stays the one picked.
    folders: Vec<Destination>,
    pub filter: String,
    /// Which of the matching folders is picked.
    pub selected: usize,
}

impl MovePicker {
    /// The folders matching the filter, case aside.
    pub fn shown(&self) -> Vec<&Destination> {
        let typed = self.filter.trim().to_lowercase();
        self.folders
            .iter()
            .filter(|d| d.path.to_lowercase().contains(&typed))
            .collect()
    }
}

/// Where mail in `from` can go: every other folder that takes mail (#103).
/// `Err` says why nowhere.
fn destinations(folders: &[Folder], from: &str) -> Result<Vec<Destination>, String> {
    if let Some(source) = folders.iter().find(|f| f.mailbox_id == from) {
        source
            .rights
            .require(Right::RemoveItems, &source.name)
            .map_err(|refused| refused.to_string())?;
    }
    let found: Vec<_> = folders
        .iter()
        .filter(|f| f.mailbox_id != from && f.rights.may(Right::AddItems))
        .map(|f| Destination {
            mailbox_id: f.mailbox_id.clone(),
            path: f.path.clone(),
        })
        .collect();
    if found.is_empty() {
        return Err("No other folder to move to".into());
    }
    Ok(found)
}

impl App {
    /// `m`: the picker, on the selected conversation.
    pub(super) fn open_move_picker(&mut self) {
        // The conversation's own account's folders, as for Archive (#237).
        let Some((account_idx, thread)) = self.selected_with_account() else {
            return;
        };
        match destinations(&self.accounts[account_idx].folders, &thread.mailbox_id) {
            Ok(folders) => {
                self.move_picker = Some(MovePicker {
                    thread,
                    folders,
                    filter: String::new(),
                    selected: 0,
                });
            }
            Err(why) => self.status = why,
        }
    }

    pub(super) fn handle_move_key(&mut self, code: KeyCode) -> AppEvent {
        let Some(picker) = self.move_picker.as_mut() else {
            return AppEvent::Continue;
        };
        let shown = picker.shown();
        let last = shown.len().saturating_sub(1);
        match code {
            KeyCode::Esc => self.move_picker = None,
            KeyCode::Down => picker.selected = (picker.selected + 1).min(last),
            KeyCode::Up => picker.selected = picker.selected.saturating_sub(1),
            KeyCode::Backspace => {
                picker.filter.pop();
                picker.selected = 0;
            }
            KeyCode::Char(c) => {
                picker.filter.push(c);
                picker.selected = 0;
            }
            KeyCode::Enter => {
                let Some(to) = shown.get(picker.selected).map(|d| (*d).clone()) else {
                    return AppEvent::Continue;
                };
                let thread = picker.thread.clone();
                self.move_picker = None;
                self.move_picked(&thread, &to);
            }
            _ => {}
        }
        AppEvent::Continue
    }

    /// Move `thread` to `to`, if it's still listed where it was.
    fn move_picked(&mut self, thread: &ThreadSummary, to: &Destination) {
        let listed = self
            .thread_position(thread)
            .filter(|&at| self.threads[at].mailbox_id == thread.mailbox_id);
        let (Some(at), Some(account_idx)) = (listed, self.account_idx_by_id(&thread.account_id))
        else {
            self.status = "Not moved: the conversation isn't in this list any more".into();
            return;
        };
        self.selected_thread = at;
        self.move_selected(account_idx, to.mailbox_id.clone(), to.path.clone());
    }
}

#[cfg(test)]
#[path = "move_picker_tests.rs"]
mod tests;
