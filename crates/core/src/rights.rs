//! What the user may do in a mailbox (`myRights`, RFC 8621 §2), and the one
//! rule every frontend and the thread actions ask before changing mail
//! (#103): a shared or read-only mailbox refuses the change up front, not
//! after the optimistic update has shown it.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::engine::models::Folder;
use crate::engine::types::FlagOp;

/// One right of `myRights`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Right {
    ReadItems,
    AddItems,
    RemoveItems,
    SetSeen,
    SetKeywords,
    CreateChild,
    Rename,
    Delete,
    Submit,
}

impl Right {
    const ALL: [Right; 9] = [
        Right::ReadItems,
        Right::AddItems,
        Right::RemoveItems,
        Right::SetSeen,
        Right::SetKeywords,
        Right::CreateChild,
        Right::Rename,
        Right::Delete,
        Right::Submit,
    ];

    fn bit(self) -> u16 {
        1 << self as u16
    }

    /// The `myRights` property.
    fn property(self) -> &'static str {
        match self {
            Right::ReadItems => "mayReadItems",
            Right::AddItems => "mayAddItems",
            Right::RemoveItems => "mayRemoveItems",
            Right::SetSeen => "maySetSeen",
            Right::SetKeywords => "maySetKeywords",
            Right::CreateChild => "mayCreateChild",
            Right::Rename => "mayRename",
            Right::Delete => "mayDelete",
            Right::Submit => "maySubmit",
        }
    }
}

/// A mailbox's `myRights`. A server that doesn't say (no `myRights`, or a
/// right left out) allows it here: the server still refuses what it must.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MailboxRights(u16);

impl MailboxRights {
    pub const ALL: MailboxRights = MailboxRights((1 << Right::ALL.len()) - 1);

    /// From a Mailbox/get `myRights` object; [`ALL`](Self::ALL) when absent.
    pub fn from_json(rights: Option<&Value>) -> Self {
        let Some(rights) = rights.and_then(Value::as_object) else {
            return Self::ALL;
        };
        let bits = Right::ALL
            .iter()
            .filter(|r| rights.get(r.property()).and_then(Value::as_bool) != Some(false))
            .fold(0, |bits, r| bits | r.bit());
        MailboxRights(bits)
    }

    pub fn may(self, right: Right) -> bool {
        self.0 & right.bit() != 0
    }

    /// These rights, less `right`.
    pub fn without(self, right: Right) -> Self {
        MailboxRights(self.0 & !right.bit())
    }

    /// `Ok` if `right` is allowed in the mailbox named `mailbox`.
    pub fn require(self, right: Right, mailbox: &str) -> Result<(), NotAllowed> {
        if self.may(right) {
            return Ok(());
        }
        Err(NotAllowed {
            right,
            mailbox: mailbox.to_owned(),
        })
    }

    /// As the cache stores them.
    pub fn bits(self) -> u16 {
        self.0
    }

    /// From the cache; a mailbox cached before rights were, allows all.
    pub fn from_bits(bits: Option<u16>) -> Self {
        bits.map_or(Self::ALL, |b| MailboxRights(b & Self::ALL.0))
    }
}

impl Default for MailboxRights {
    fn default() -> Self {
        Self::ALL
    }
}

/// A change the mailbox's rights don't allow.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", self.describe())]
pub struct NotAllowed {
    pub right: Right,
    /// The mailbox's name.
    pub mailbox: String,
}

impl NotAllowed {
    fn describe(&self) -> String {
        let what = match self.right {
            Right::SetSeen => "mark messages read or unread in",
            Right::SetKeywords => "star or unstar messages in",
            Right::RemoveItems => "move or delete messages from",
            Right::AddItems => "move messages into",
            Right::ReadItems => "read messages in",
            Right::CreateChild => "create folders in",
            Right::Rename => "rename",
            Right::Delete => "delete",
            Right::Submit => "send from",
        };
        format!("You can't {what} {}", self.mailbox)
    }
}

/// The right a flag change needs.
pub(crate) fn right_for_flag(op: FlagOp) -> Right {
    match op {
        FlagOp::SetSeen(_) => Right::SetSeen,
        FlagOp::SetFlagged(_) => Right::SetKeywords,
    }
}

fn require(folders: &[Folder], mailbox_id: &str, right: Right) -> Result<(), NotAllowed> {
    // A mailbox not in the list is unknown here, not refused: the server
    // decides.
    let Some(folder) = folders.iter().find(|f| f.mailbox_id == mailbox_id) else {
        return Ok(());
    };
    folder.rights.require(right, &folder.name)
}

/// May a flag change happen to mail listed in `mailbox_id`?
pub fn check_flag(folders: &[Folder], mailbox_id: &str, op: FlagOp) -> Result<(), NotAllowed> {
    require(folders, mailbox_id, right_for_flag(op))
}

/// May mail move from `from_mailbox_id` to `to_mailbox_id` (Trash included)?
pub fn check_move(
    folders: &[Folder],
    from_mailbox_id: &str,
    to_mailbox_id: &str,
) -> Result<(), NotAllowed> {
    require(folders, from_mailbox_id, Right::RemoveItems)?;
    require(folders, to_mailbox_id, Right::AddItems)
}

#[cfg(test)]
#[path = "rights_tests.rs"]
mod tests;
