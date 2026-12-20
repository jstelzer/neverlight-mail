//! `mailto:` links (#330): the TUI's argument (`neverlight-mail-tui
//! mailto:…`, read before the terminal is taken), or a link followed in a
//! message's original. Core reads the link (`mailto::parse`); it only fills
//! compose, never sends. Compose takes every key, so a link waits only for
//! a message being written, which it never replaces: `main` runs
//! `deliver_pending_mailto` before each frame.

use neverlight_mail_core::mailto::{self, MailtoRequest};
use neverlight_mail_core::mime::open_link;
use ratatui_textarea::TextArea;

use crate::compose::{ComposeField, ComposeMode};

use super::App;

impl App {
    /// Hold `request` until compose can open with it.
    pub fn open_mailto(&mut self, request: MailtoRequest) {
        self.pending_mailto = Some(request);
        if self.compose.is_some() {
            self.status = "The mail link opens when you close this message".into();
        }
    }

    /// A link followed in a message: mail opens compose here, the web the
    /// browser; any other scheme is refused (#281). What to show for it.
    pub(super) fn follow_link(&mut self, url: &str) -> String {
        if !mailto::is_mailto(url) {
            return match open_link(url) {
                Ok(()) => format!("Opened {url}"),
                Err(refused) => refused.to_string(),
            };
        }
        match mailto::parse(url) {
            Ok(request) => {
                self.open_mailto(request);
                self.status.clone()
            }
            Err(why) => format!("Can't open the mail link: {why}"),
        }
    }

    /// Open compose with the waiting link, unless a message is being written.
    pub fn deliver_pending_mailto(&mut self) {
        if self.compose.is_some() {
            return;
        }
        let Some(link) = self.pending_mailto.take() else {
            return;
        };
        self.start_compose(ComposeMode::New);
        let Some(state) = self.compose.as_mut() else {
            return;
        };
        state.to = link.to.clone();
        state.cc = link.cc.clone();
        state.bcc = link.bcc.clone();
        state.subject = link.subject.clone();
        state.body = TextArea::new(link.body.lines().map(String::from).collect());
        state.active_field = if link.to.is_empty() {
            ComposeField::To
        } else {
            ComposeField::Body
        };
        if let Some(notice) = link.notice() {
            self.status = format!("{notice} — {}", self.status);
        }
    }
}

#[cfg(test)]
#[path = "mailto_tests.rs"]
mod tests;
