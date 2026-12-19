//! An opened conversation marked read after the chosen wait (#325), as
//! COSMIC and the Mac do. The choice is the TUI's own (`tui.json`, core's
//! `ClientPrefs`); `T` steps through it.

use neverlight_mail_core::config::Client;
use neverlight_mail_core::models::ThreadSummary;

use super::{App, BgResult};

/// Whether a wait started at `started` marks `thread_id` read now: only if
/// nothing since started a newer one (another conversation opened, `R`
/// pressed), and the thread is still the one open and selected, and still
/// unread.
pub(super) fn due(
    started: u64,
    current: u64,
    thread_id: &str,
    open: Option<&str>,
    selected: Option<&ThreadSummary>,
) -> bool {
    started == current
        && open == Some(thread_id)
        && selected.is_some_and(|t| t.thread_id == thread_id && t.unread_count > 0)
}

impl App {
    /// A conversation opened: start its wait, if it has unread mail and the
    /// choice isn't never. Any wait before it is dropped.
    pub(super) fn start_mark_read(&mut self, thread: &ThreadSummary) {
        self.mark_read_epoch += 1;
        if thread.unread_count == 0 {
            return;
        }
        let Some(wait) = self.prefs.mark_read.delay() else {
            return;
        };
        let epoch = self.mark_read_epoch;
        let thread_id = thread.thread_id.clone();
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            let _ = tx.send(BgResult::MarkReadDue { thread_id, epoch });
        });
    }

    /// A pending wait no longer applies (`R` pressed).
    pub(super) fn cancel_mark_read(&mut self) {
        self.mark_read_epoch += 1;
    }

    pub(super) fn apply_mark_read_due(&mut self, thread_id: String, epoch: u64) {
        let open = self.open_thread.as_deref();
        if due(
            epoch,
            self.mark_read_epoch,
            &thread_id,
            open,
            self.selected(),
        ) {
            self.toggle_read();
        }
    }

    /// `T`: the next choice, saved.
    pub(super) fn next_mark_read(&mut self) {
        self.prefs.mark_read = self.prefs.mark_read.next();
        let label = self.prefs.mark_read.label();
        self.status = match self.prefs.save(Client::Tui) {
            Ok(()) => format!("Mark opened conversations read: {label}"),
            Err(e) => format!("Mark opened conversations read: {label} (not saved: {e})"),
        };
    }
}

#[cfg(test)]
#[path = "mark_read_tests.rs"]
mod tests;
