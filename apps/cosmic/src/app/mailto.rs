//! `mailto:` links (#330): from the desktop (the app's argument, or another
//! launch handing it over D-Bus) or followed in a message. Core reads the
//! link (`mailto::parse`); it only fills compose, never sends. A link waits
//! for an account and for any open dialog, compose above all, so a message
//! being written is never replaced: `deliver_pending_mailto` runs after
//! every update.

use cosmic::widget::text_editor;
use neverlight_mail_core::mailto::{self, MailtoRequest};
use neverlight_mail_core::mime::open_link;

use super::drafts::ComposeDraft;
use super::{AppModel, SettingsDialog};

/// The flags the app starts with: a `mailto:` link given as its argument
/// (the desktop entry's `%u`). Under single-instance, a second launch with
/// one hands it to the running app as the `mailto` action.
#[derive(Debug, Clone, Default)]
pub struct Flags {
    link: Option<String>,
}

/// The D-Bus action a second launch sends its link as.
const ACTION: &str = "mailto";

impl Flags {
    /// The first argument, if there is one: core refuses one that isn't a
    /// `mailto:` link, and the app says so.
    pub fn from_args(mut args: impl Iterator<Item = String>) -> Self {
        Flags { link: args.next() }
    }
}

impl cosmic::app::CosmicFlags for Flags {
    type SubCommand = &'static str;
    type Args = Vec<String>;

    fn action(&self) -> Option<&Self::SubCommand> {
        self.link.as_ref().map(|_| &ACTION)
    }

    fn args(&self) -> Vec<&str> {
        self.link.iter().map(String::as_str).collect()
    }
}

impl AppModel {
    /// The link the app was started with.
    pub(super) fn start_with(&mut self, flags: Flags) {
        if let Some(link) = flags.link {
            self.open_mailto(&link);
        }
    }

    /// Another launch's link, over D-Bus.
    #[cfg(target_os = "linux")]
    pub(super) fn activated(&mut self, msg: cosmic::dbus_activation::Message) {
        use cosmic::dbus_activation::Details;
        match msg.msg {
            Details::ActivateAction { action, args } if action == ACTION => {
                for link in args {
                    self.open_mailto(&link);
                }
            }
            Details::Open { url } => {
                for link in url {
                    self.open_mailto(link.as_str());
                }
            }
            Details::ActivateAction { .. } | Details::Activate => {}
        }
    }

    /// A link followed in a message: mail opens compose here, the web the
    /// browser; any other scheme is refused (#281).
    pub(super) fn follow_link(&mut self, url: &str) {
        if mailto::is_mailto(url) {
            // The original's dialog would sit over compose.
            if self.original.as_ref().is_some_and(|s| s.in_dialog()) {
                self.original = None;
            }
            self.open_mailto(url);
            return;
        }
        self.status_message = match open_link(url) {
            Ok(()) => format!("Opened {url}"),
            Err(refused) => refused.to_string(),
        };
    }

    /// Read `link` and hold it until compose can open with it.
    pub(super) fn open_mailto(&mut self, link: &str) {
        match mailto::parse(link) {
            Ok(request) => {
                self.pending_mailto = Some(request);
                if self.mailto_blocked() {
                    self.status_message = if self.compose_phase.is_open() {
                        "The mail link opens when you close this message".into()
                    } else {
                        "The mail link opens when you close this dialog".into()
                    };
                }
            }
            Err(why) => self.status_message = format!("Can't open the mail link: {why}"),
        }
    }

    /// Open compose with the waiting link, if nothing is in the way.
    pub(super) fn deliver_pending_mailto(&mut self) {
        if self.pending_mailto.is_none() || self.mailto_blocked() {
            return;
        }
        let Some(link) = self.pending_mailto.take() else {
            return;
        };
        if self.accounts.is_empty() {
            self.status_message =
                "Can't open the mail link: there's no account to write from".into();
            return;
        }
        self.fill_compose(link);
    }

    /// A dialog is up (compose's own included), or the first account is
    /// being set up: compose can't open now.
    fn mailto_blocked(&self) -> bool {
        self.compose_phase.is_open()
            || self.setup_model.is_some()
            || self.confirm_delete_account_id.is_some()
            || self.settings_dialog != SettingsDialog::Hidden
            || self.auto_reply.is_some()
            || self.masked_dialog.is_some()
            || self.folder_dialog.is_some()
            || self.contacts_dialog.is_some()
            || self.original.as_ref().is_some_and(|s| s.in_dialog())
    }

    fn fill_compose(&mut self, link: MailtoRequest) {
        self.open_new_compose();
        self.compose_to = link.to.clone();
        self.compose_subject = link.subject.clone();
        self.compose_body = text_editor::Content::with_text(&link.body);
        if let Some(notice) = link.notice() {
            self.status_message = notice;
        }
        self.compose_draft = ComposeDraft::with_copies(link.cc, link.bcc);
    }
}

#[cfg(test)]
#[path = "mailto_tests.rs"]
mod tests;
