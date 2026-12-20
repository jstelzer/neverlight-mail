use std::time::Instant;

use neverlight_mail_core::drafts::{DraftId, RespondsTo};
use neverlight_mail_core::models::AttachmentData;
use neverlight_mail_core::reply::ReplyScope;
use ratatui_textarea::TextArea;

// ---------------------------------------------------------------------------
// Compose state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposeMode {
    New,
    Reply(ReplyScope),
    Forward,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ComposeField {
    #[default]
    To,
    Cc,
    /// Blind copies (#350): sent, never shown to the others.
    Bcc,
    Subject,
    Body,
    /// The attachment list: Left/Right pick one, Delete removes it.
    Attachments,
}

/// Where compose is: keys mean different things in each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComposeStep {
    Editing,
    /// Ctrl-A asked for a file; the path typed so far. Enter attaches it.
    Attaching(String),
    /// Ctrl-X asked; `y` discards, any other key keeps editing.
    ConfirmDiscard,
    /// Waiting on the server; keys are ignored.
    Sending,
}

/// The draft compose saves to (#10).
#[derive(Debug, Default)]
pub struct ComposeDraft {
    /// Made on the first edit: text a reply or forward fills in isn't one.
    pub id: Option<DraftId>,
    /// Counts edits; a delayed save runs only if no edit came after it.
    pub edits: u64,
    pub last_push: Option<Instant>,
    /// Empty: the server's identity supplies one at send.
    pub from: String,
    pub attachments: Attachments,
}

/// Whether the saved draft has compose's attachments. Saving them again
/// replaces the stored copies, so it happens only after they change.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Attachments {
    /// Changed since the last save, or never saved (a new draft, a forward).
    #[default]
    Changed,
    Saved,
}

/// What To or Cc suggests from the address book (#179), under one field at
/// a time. `asked` counts lookups, so an answer to an older one (typing
/// went on) is dropped.
#[derive(Debug, Default)]
pub struct Suggestions {
    pub field: ComposeField,
    pub asked: u64,
    pub shown: Vec<neverlight_mail_core::contacts::Contact>,
    /// The one Enter takes.
    pub selected: usize,
}

pub struct ComposeState {
    pub account_id: Option<String>,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: TextArea<'static>,
    pub attachments: Vec<AttachmentData>,
    /// The attachment Left/Right and Delete act on.
    pub selected_attachment: usize,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    /// The message replied to or forwarded, marked when this is sent.
    pub responds_to: Option<RespondsTo>,
    pub active_field: ComposeField,
    pub step: ComposeStep,
    pub draft: ComposeDraft,
    pub suggestions: Suggestions,
}

impl ComposeField {
    /// To, Cc or Bcc: an address list, with contacts suggested (#179).
    pub fn is_recipients(self) -> bool {
        matches!(self, Self::To | Self::Cc | Self::Bcc)
    }
}

impl ComposeState {
    /// The address list `field` holds, if it holds one.
    pub fn recipients_mut(&mut self, field: ComposeField) -> Option<&mut String> {
        match field {
            ComposeField::To => Some(&mut self.to),
            ComposeField::Cc => Some(&mut self.cc),
            ComposeField::Bcc => Some(&mut self.bcc),
            ComposeField::Subject | ComposeField::Body | ComposeField::Attachments => None,
        }
    }
}

impl Default for ComposeState {
    fn default() -> Self {
        let mut body = TextArea::default();
        body.set_cursor_line_style(ratatui::style::Style::default());
        Self {
            account_id: None,
            to: String::new(),
            cc: String::new(),
            bcc: String::new(),
            subject: String::new(),
            body,
            attachments: Vec::new(),
            selected_attachment: 0,
            in_reply_to: None,
            references: None,
            responds_to: None,
            active_field: ComposeField::To,
            step: ComposeStep::Editing,
            draft: ComposeDraft::default(),
            suggestions: Suggestions::default(),
        }
    }
}

// ---------------------------------------------------------------------------
// Compose helpers — lifted from neverlight-mail GUI
// ---------------------------------------------------------------------------

pub fn quote_body(body: &str, from: &str, date: &str) -> String {
    let quoted: String = body
        .lines()
        .map(|line| format!("> {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    format!("On {date}, {from} wrote:\n{quoted}\n")
}

pub fn forward_body(body: &str, from: &str, date: &str, subject: &str) -> String {
    format!(
        "---------- Forwarded message ----------\n\
         From: {from}\n\
         Date: {date}\n\
         Subject: {subject}\n\n\
         {body}\n"
    )
}

/// A byte count for display: `512 B`, `1.5 KB`, `2.0 MB`.
pub fn human_size(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    match bytes as f64 {
        b if b < KB => format!("{bytes} B"),
        b if b < KB * KB => format!("{:.1} KB", b / KB),
        b => format!("{:.1} MB", b / (KB * KB)),
    }
}

pub fn build_references(in_reply_to: Option<&str>, message_id: &str) -> String {
    match in_reply_to {
        Some(irt) => format!("{irt} {message_id}"),
        None => message_id.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_body_prefixes_lines() {
        let result = quote_body("line 1\nline 2", "Alice", "2026-01-15");
        assert_eq!(result, "On 2026-01-15, Alice wrote:\n> line 1\n> line 2\n");
    }

    #[test]
    fn quote_body_empty() {
        let result = quote_body("", "Bob", "2026-02-01");
        // Empty string has zero lines, so no "> " prefix — just the header
        assert_eq!(result, "On 2026-02-01, Bob wrote:\n\n");
    }

    #[test]
    fn forward_body_includes_header_block() {
        let result = forward_body("Hello world", "Alice", "2026-01-15", "Test Subject");
        assert!(result.starts_with("---------- Forwarded message ----------\n"));
        assert!(result.contains("From: Alice\n"));
        assert!(result.contains("Date: 2026-01-15\n"));
        assert!(result.contains("Subject: Test Subject\n"));
        assert!(result.contains("Hello world\n"));
    }

    #[test]
    fn human_size_picks_the_unit() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(2 * 1024 * 1024), "2.0 MB");
    }

    #[test]
    fn build_references_with_in_reply_to() {
        let result = build_references(Some("<abc@example.com>"), "<def@example.com>");
        assert_eq!(result, "<abc@example.com> <def@example.com>");
    }

    #[test]
    fn build_references_without_in_reply_to() {
        let result = build_references(None, "<def@example.com>");
        assert_eq!(result, "<def@example.com>");
    }
}
