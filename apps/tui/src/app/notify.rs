//! New-mail notices (#328): off until chosen with `N`, shown by the
//! terminal itself on an escape sequence, so they work over ssh and need no
//! library. Core's `NewMailWatch` tells what's new when a folder sync lands.
//!
//! Only the active account refreshes, so while notices are on the others'
//! folders are read when their push reports a change. Those counts are kept
//! apart from `AccountState::folders`: that being empty is what loads the
//! rest of an account when it's switched to.

use neverlight_mail_core::config::{Client, TerminalNotice};
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::Folder;
use neverlight_mail_core::policy::{Doing, NewMailWatch, Notify};

use super::{App, BgResult};

/// What one account's notices go by.
#[derive(Default)]
pub struct AccountNews {
    pub(super) watch: NewMailWatch,
    /// Its folders at the last sync; empty before the first.
    seen: Vec<Folder>,
    check: Check,
}

/// Reading the folders of an account that isn't active: one at a time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Check {
    #[default]
    Idle,
    Running,
    /// Something changed since it was sent: read again after it.
    Again,
}

/// How a sequence gets to the terminal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Passage {
    #[default]
    Direct,
    /// Wrapped for tmux, which passes nothing else on (and this only with
    /// its `allow-passthrough`). Zellij passes the plain sequences.
    Tmux,
}

impl Passage {
    /// `terminal` is what it calls itself (XTVERSION), which tells also
    /// over ssh; `tmux_env` is whether `TMUX` is set.
    pub fn detect(terminal: Option<&str>, tmux_env: bool) -> Self {
        match terminal {
            Some(name) if name.starts_with("tmux") => Self::Tmux,
            _ if tmux_env => Self::Tmux,
            _ => Self::Direct,
        }
    }
}

/// The bytes that make the terminal show `text` for `account`. The label is
/// the user's, but nothing in it may end the sequence or add a field.
fn sequence(notice: TerminalNotice, passage: Passage, account: &str, text: &str) -> Vec<u8> {
    let account: String = account
        .chars()
        .map(|c| match c {
            ';' => ',',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let osc = match notice {
        TerminalNotice::Bell => return vec![0x07],
        // The text first: one starting with a number is another command
        // to some terminals (`9;4`, progress).
        TerminalNotice::Osc9 => format!("\x1b]9;{text} ({account})\x07"),
        TerminalNotice::Osc777 => format!("\x1b]777;notify;{account};{text}\x07"),
    };
    match passage {
        Passage::Direct => osc.into_bytes(),
        Passage::Tmux => {
            format!("\x1bPtmux;{}\x1b\\", osc.replace('\x1b', "\x1b\x1b")).into_bytes()
        }
    }
}

/// `N`'s next choice.
fn next(notify: Notify, notice: TerminalNotice) -> (Notify, TerminalNotice) {
    match (notify, notice) {
        (Notify::Off, _) => (Notify::On, TerminalNotice::Osc9),
        (Notify::On, TerminalNotice::Osc9) => (Notify::On, TerminalNotice::Osc777),
        (Notify::On, TerminalNotice::Osc777) => (Notify::On, TerminalNotice::Bell),
        (Notify::On, TerminalNotice::Bell) => (Notify::Off, TerminalNotice::Osc9),
    }
}

fn label(notify: Notify, notice: TerminalNotice) -> &'static str {
    match (notify, notice) {
        (Notify::Off, _) => "off",
        (Notify::On, TerminalNotice::Osc9) => "terminal notification (OSC 9), sample sent",
        (Notify::On, TerminalNotice::Osc777) => "terminal notification (OSC 777), sample sent",
        (Notify::On, TerminalNotice::Bell) => "bell, sample sent",
    }
}

impl App {
    /// `account_idx`'s folders as a sync just read them: a notice if that
    /// brings new mail. The counts are kept also while notices are off, so
    /// the client's own changes don't pile up.
    pub(super) fn announce_new_mail(&mut self, account_idx: usize, after: &[Folder]) {
        let acct = &mut self.accounts[account_idx];
        let new = acct.news.watch.synced(&acct.news.seen, after);
        acct.news.seen = after.to_vec();
        if let (Notify::On, Some(new)) = (self.prefs.notify, new) {
            let account = acct.config.label.clone();
            self.send_notice(&account, &new.describe());
        }
    }

    fn send_notice(&mut self, account: &str, text: &str) {
        let bytes = sequence(self.prefs.terminal_notice, self.passage, account, text);
        self.notices.extend(bytes);
    }

    /// Notices to write to the terminal, between frames.
    pub fn take_notices(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.notices)
    }

    pub fn set_passage(&mut self, passage: Passage) {
        self.passage = passage;
    }

    /// `N`: the next choice, saved, with a sample: whether a terminal shows
    /// a sequence can't be asked.
    pub(super) fn next_notice(&mut self) {
        let was = self.prefs.notify;
        (self.prefs.notify, self.prefs.terminal_notice) =
            next(self.prefs.notify, self.prefs.terminal_notice);
        let label = label(self.prefs.notify, self.prefs.terminal_notice);
        self.status = match self.prefs.save(Client::Tui) {
            Ok(()) => format!("New-mail notices: {label}"),
            Err(e) => format!("New-mail notices: {label} (not saved: {e})"),
        };
        if self.prefs.notify == Notify::On {
            self.send_notice("sample", "New mail shows like this");
        }
        if (was, self.prefs.notify) == (Notify::Off, Notify::On) {
            self.start_watching_others();
        }
    }

    /// Notices were just turned on: the other accounts' counts weren't kept
    /// meanwhile, so they start from now.
    fn start_watching_others(&mut self) {
        for idx in 0..self.accounts.len() {
            if idx != self.active_account {
                let news = &mut self.accounts[idx].news;
                news.watch = NewMailWatch::default();
                news.seen.clear();
                self.check_for_new_mail(idx);
            }
        }
    }

    /// Something may have changed in an account that isn't active: read its
    /// folders, if notices are on. Nothing on screen changes.
    pub(super) fn check_for_new_mail(&mut self, account_idx: usize) {
        if self.prefs.notify == Notify::Off || account_idx == self.active_account {
            return;
        }
        let Some(acct) = self.accounts.get_mut(account_idx) else {
            return;
        };
        let Some(client) = acct.client.clone() else {
            return;
        };
        if acct.news.check != Check::Idle {
            acct.news.check = Check::Again;
            return;
        }
        acct.news.check = Check::Running;
        let account_id = acct.config.id.clone();
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let result = neverlight_mail_core::sync::sync_mailboxes(&client, &cache, &account_id)
                .await
                .map_err(Failure::from);
            let _ = tx.send(BgResult::NewMailCheck {
                account_idx,
                result,
            });
        });
    }

    pub(super) fn apply_new_mail_check(
        &mut self,
        account_idx: usize,
        result: Result<Vec<Folder>, Failure>,
    ) {
        let check = std::mem::take(&mut self.accounts[account_idx].news.check);
        // Switched to meanwhile: its own refresh tells, with newer counts.
        if account_idx == self.active_account {
            return;
        }
        match result {
            Ok(folders) => {
                self.accounts[account_idx].sync_retry.succeeded();
                self.announce_new_mail(account_idx, &folders);
                if check == Check::Again {
                    self.check_for_new_mail(account_idx);
                }
            }
            Err(e) => {
                let label = &self.accounts[account_idx].config.label;
                log::error!("New-mail check failed for '{label}': {e}");
                self.status = format!("{label}: can't check for new mail: {e}");
                self.handle_failure(account_idx, &e, Doing::Sync);
            }
        }
    }
}

#[cfg(test)]
#[path = "notify_tests.rs"]
mod tests;
