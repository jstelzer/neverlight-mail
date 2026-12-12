//! Spam training on moves (#104): `$junk` and `$notjunk` are registered
//! keywords (RFC 5788 registry) that servers such as Fastmail learn from.
//! A move into Junk says "this is spam"; a move out of Junk, other than to
//! Trash, says "this isn't".

use serde_json::{Map, Value, json};

use crate::engine::mailbox;
use crate::engine::models::Folder;

/// What a move tells the server's spam filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JunkTraining {
    /// Neither mailbox is Junk, or Junk mail is being deleted.
    Leave,
    /// Into Junk: set `$junk`, clear `$notjunk`.
    MarkJunk,
    /// Out of Junk, not to Trash: set `$notjunk`, clear `$junk`.
    MarkNotJunk,
}

impl JunkTraining {
    /// The training for a move between two of the account's mailboxes.
    /// Without a Junk mailbox there's nothing to learn.
    pub fn for_move(folders: &[Folder], from_mailbox: &str, to_mailbox: &str) -> Self {
        let Some(junk) = mailbox::find_by_role(folders, "junk") else {
            return Self::Leave;
        };
        let trash = mailbox::find_by_role(folders, "trash");
        if to_mailbox == junk && from_mailbox != junk {
            Self::MarkJunk
        } else if from_mailbox == junk && to_mailbox != junk && trash.as_deref() != Some(to_mailbox)
        {
            Self::MarkNotJunk
        } else {
            Self::Leave
        }
    }
}

/// The `Email/set` patch that moves an email from one mailbox to another,
/// with its spam training. One patch, so the move and the keywords change
/// together or not at all.
pub(crate) fn move_patch(from_mailbox: &str, to_mailbox: &str, junk: JunkTraining) -> Value {
    let mut patch = Map::new();
    patch.insert(format!("mailboxIds/{from_mailbox}"), Value::Null);
    patch.insert(format!("mailboxIds/{to_mailbox}"), json!(true));
    let (set, clear) = match junk {
        JunkTraining::Leave => return Value::Object(patch),
        JunkTraining::MarkJunk => ("$junk", "$notjunk"),
        JunkTraining::MarkNotJunk => ("$notjunk", "$junk"),
    };
    patch.insert(format!("keywords/{set}"), json!(true));
    patch.insert(format!("keywords/{clear}"), Value::Null);
    Value::Object(patch)
}

#[cfg(test)]
#[path = "junk_tests.rs"]
mod tests;
