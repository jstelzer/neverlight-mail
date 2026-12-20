//! When new mail is announced, and what the notice says (#329).
//!
//! Told from the folders' unread counts across a folder sync, as the Mac
//! does: no extra request, and mail filtered into a folder counts too. The
//! client's own changes also raise counts (an unread message moved, one
//! marked unread), so they're noted here and don't count as new.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::engine::models::Folder;

/// Whether a client announces new mail: off until the user turns it on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Notify {
    #[default]
    Off,
    On,
}

/// Unread mail that came in since the last sync, in one account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewMail {
    pub inbox: u32,
    /// In every folder, the inbox included.
    pub total: u32,
}

impl NewMail {
    /// "New mail: 2 messages in Inbox". No sender or subject: a notice can
    /// show on a locked or shared screen.
    pub fn describe(self) -> String {
        let (count, place) = match self.inbox {
            0 => (self.total, ""),
            inbox => (inbox, " in Inbox"),
        };
        let noun = if count == 1 { "message" } else { "messages" };
        format!("New mail: {count} {noun}{place}")
    }
}

/// One account's new mail, from one folder sync to the next.
#[derive(Debug, Default)]
pub struct NewMailWatch {
    /// Unread this client itself added to a mailbox, not yet seen in its
    /// count: a sync sent before the change still shows the old one.
    own: HashMap<String, u32>,
}

impl NewMailWatch {
    /// This client put `unread` unread messages in a mailbox: moved them
    /// there, or marked them unread.
    pub fn added(&mut self, mailbox_id: &str, unread: u32) {
        if unread > 0 {
            *self.own.entry(mailbox_id.to_owned()).or_default() += unread;
        }
    }

    /// This client took `unread` unread messages out of a mailbox: moved
    /// them away, or marked them read.
    pub fn removed(&mut self, mailbox_id: &str, unread: u32) {
        self.take(mailbox_id, unread);
    }

    /// A change failed: what it would have added can't be told from the
    /// rest any more, so none is expected.
    pub fn failed(&mut self) {
        self.own.clear();
    }

    /// A folder sync replaced `before` with `after`. `None` when nothing
    /// new came in. A folder not in `before` has no count to compare, so an
    /// account's first sync announces nothing.
    pub fn synced(&mut self, before: &[Folder], after: &[Folder]) -> Option<NewMail> {
        let mut new = NewMail { inbox: 0, total: 0 };
        for folder in after {
            let Some(was) = before.iter().find(|f| f.mailbox_id == folder.mailbox_id) else {
                continue;
            };
            let more = folder.unread_count.saturating_sub(was.unread_count);
            let more = more - self.take(&folder.mailbox_id, more);
            match folder.role.as_deref() {
                // Nothing to read: spam, deleted mail, the user's own.
                Some("junk" | "trash" | "drafts" | "sent") => continue,
                Some("inbox") => new.inbox += more,
                _ => {}
            }
            new.total += more;
        }
        (new.total > 0).then_some(new)
    }

    /// Up to `count` of the mailbox's own changes, and how many there were.
    fn take(&mut self, mailbox_id: &str, count: u32) -> u32 {
        let Some(own) = self.own.get_mut(mailbox_id) else {
            return 0;
        };
        let taken = count.min(*own);
        *own -= taken;
        if *own == 0 {
            self.own.remove(mailbox_id);
        }
        taken
    }
}

#[cfg(test)]
#[path = "new_mail_tests.rs"]
mod tests;
