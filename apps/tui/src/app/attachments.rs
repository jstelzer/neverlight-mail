//! A received conversation's attachments (#40): `v` lists them, `s` saves
//! the selected one to Downloads, `o` opens it in the system's app for its
//! type. Both go through core (`attachment::save`, `attachment::open`), which
//! cleans the sender's file name and never replaces a file.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent};
use neverlight_mail_core::attachment::{self, OpenError};
use neverlight_mail_core::models::AttachmentData;

use super::{App, AppEvent, BgResult};

/// How much of a text attachment the preview shows inline, in bytes.
const INLINE_TEXT_MAX: usize = 64 * 1024;

/// The attachment list's keys, shown in its title.
pub const PICKER_KEYS: &str = "j/k move · s save · o open · Esc close";

/// A save or an open finished.
pub enum AttachmentResult {
    Saved(Result<PathBuf, String>),
    Opened(Result<PathBuf, OpenError>),
}

impl App {
    /// The open conversation's attachments, oldest email first: the order
    /// the list shows them in.
    pub fn received_attachments(&self) -> impl Iterator<Item = &AttachmentData> {
        self.conversation.iter().flat_map(|e| &e.attachments)
    }

    /// `v`: list the open conversation's attachments.
    pub(super) fn open_attachment_list(&mut self) {
        if self.received_attachments().next().is_none() {
            self.status = "No attachments".into();
            return;
        }
        self.attachment_list = Some(0);
    }

    /// A key while the attachment list is open; `selected` is its row.
    pub(super) fn handle_attachment_key(&mut self, key: KeyEvent, selected: usize) -> AppEvent {
        let last = self.received_attachments().count().saturating_sub(1);
        match key.code {
            KeyCode::Esc | KeyCode::Char('v' | 'q') => self.attachment_list = None,
            KeyCode::Up | KeyCode::Char('k') => {
                self.attachment_list = Some(selected.saturating_sub(1));
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.attachment_list = Some((selected + 1).min(last));
            }
            KeyCode::Char('s') => self.spawn_save_attachment(selected),
            KeyCode::Char('o') | KeyCode::Enter => self.spawn_open_attachment(selected),
            _ => {}
        }
        AppEvent::Continue
    }

    /// The conversation changed under the list: keep the row if it's still
    /// there, else the last one; close the list when nothing is left.
    pub(super) fn refit_attachment_list(&mut self) {
        let Some(selected) = self.attachment_list else {
            return;
        };
        let count = self.received_attachments().count();
        self.attachment_list = match count {
            0 => None,
            n => Some(selected.min(n - 1)),
        };
    }

    fn spawn_save_attachment(&mut self, index: usize) {
        let Some(att) = self.received_attachments().nth(index).cloned() else {
            return;
        };
        self.status = format!("Saving {}…", att.filename);
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let result = attachment::save(&attachment::downloads_dir(), &att).await;
            let _ = tx.send(BgResult::Attachment(AttachmentResult::Saved(result)));
        });
    }

    fn spawn_open_attachment(&mut self, index: usize) {
        let Some(att) = self.received_attachments().nth(index).cloned() else {
            return;
        };
        if !attachment::may_open(&att.filename) {
            let refused = OpenError::NotOpenable(attachment::safe_filename(&att.filename));
            self.status = format!("{refused}; s saves it");
            return;
        }
        self.status = format!("Opening {}…", att.filename);
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let result = attachment::open(&att).await;
            let _ = tx.send(BgResult::Attachment(AttachmentResult::Opened(result)));
        });
    }

    pub(super) fn apply_attachment(&mut self, result: AttachmentResult) {
        self.status = match result {
            AttachmentResult::Saved(Ok(path)) => format!("Saved {}", path.display()),
            AttachmentResult::Opened(Ok(path)) => format!("Opened {}", path.display()),
            AttachmentResult::Saved(Err(why)) => why,
            AttachmentResult::Opened(Err(why)) => why.to_string(),
        };
    }
}

/// A text attachment as the preview shows it under its email: a rule with
/// its name and size, then its text, at most `INLINE_TEXT_MAX` bytes.
/// Control characters other than newline and tab are dropped: it's the
/// sender's text, and an escape sequence would reach the terminal.
pub(super) fn inline_text(att: &AttachmentData) -> String {
    let size = crate::compose::human_size(att.data.len());
    let shown = &att.data[..att.data.len().min(INLINE_TEXT_MAX)];
    let text: String = String::from_utf8_lossy(shown)
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    // Core cleans names on decode and load; clean again, it goes to the terminal.
    let name = attachment::safe_filename(&att.filename);
    let mut out = format!("\n\n── {name} ({size}) ──\n\n{}", text.trim_end());
    if att.data.len() > INLINE_TEXT_MAX {
        out.push_str("\n\n[… cut here; v lists attachments to save or open the whole file]");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(name: &str, data: &[u8]) -> AttachmentData {
        AttachmentData {
            filename: name.into(),
            mime_type: "application/octet-stream".into(),
            data: data.to_vec(),
        }
    }

    #[test]
    fn inline_text_has_a_heading_and_no_escape_sequences() {
        let shown = inline_text(&text("notes.md", b"# Title\r\n\x1b[2Jgone\tok\n"));
        assert_eq!(shown, "\n\n── notes.md (21 B) ──\n\n# Title\n[2Jgone\tok");
    }

    #[test]
    fn long_inline_text_is_cut() {
        let shown = inline_text(&text("big.log", &vec![b'x'; INLINE_TEXT_MAX + 10]));
        assert!(shown.ends_with("save or open the whole file]"), "{shown}");
        assert_eq!(shown.matches('x').count(), INLINE_TEXT_MAX);
    }
}
