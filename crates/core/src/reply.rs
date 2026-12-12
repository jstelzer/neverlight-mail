//! Who a reply goes to (#39): the same rules in every frontend.
//!
//! Reply goes to the original's Reply-To, else its From. Reply all also
//! copies the original's To and Cc, without your own addresses, anything
//! already in To, or duplicates. Replying to a message you sent goes to its
//! recipients instead of back to you.

use crate::engine::address::{Recipient, format_address, parse_unfinished_address_list};
use crate::engine::models::MessageSummary;
use crate::engine::submit::{Identity, identity_permitting};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyScope {
    /// The author (or Reply-To) only.
    Sender,
    /// The author and everyone else the original went to.
    All,
}

/// The address lists to put in compose, as display forms.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReplyRecipients {
    pub to: String,
    pub cc: String,
}

/// The original's address lists, as `MessageSummary` holds them.
#[derive(Debug, Clone, Copy)]
pub struct Original<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub cc: &'a str,
    pub reply_to: Option<&'a str>,
}

impl<'a> From<&'a MessageSummary> for Original<'a> {
    fn from(m: &'a MessageSummary) -> Self {
        Original {
            from: &m.from,
            to: &m.to,
            cc: &m.cc,
            reply_to: m.reply_to.as_deref(),
        }
    }
}

/// Your addresses: the account's configured ones, and any an identity
/// allows sending as (exactly or by `*@domain`).
#[derive(Debug, Clone, Copy)]
pub struct Own<'a> {
    pub configured: &'a [String],
    pub identities: &'a [Identity],
}

impl Own<'_> {
    fn contains(&self, email: &str) -> bool {
        self.configured
            .iter()
            .any(|c| c.trim().eq_ignore_ascii_case(email))
            || identity_permitting(self.identities, email).is_some()
    }
}

pub fn recipients(original: Original<'_>, scope: ReplyScope, own: Own<'_>) -> ReplyRecipients {
    let from = parse_unfinished_address_list(original.from);
    let primary = if from.iter().any(|r| own.contains(&r.email)) {
        parse_unfinished_address_list(original.to)
    } else {
        original
            .reply_to
            .map(parse_unfinished_address_list)
            .filter(|list| !list.is_empty())
            .unwrap_or(from)
    };

    let mut to = Vec::new();
    for r in primary.iter().filter(|r| !own.contains(&r.email)) {
        push_new(&mut to, &[], r);
    }
    if to.is_empty() {
        // A note to yourself: reply to it the same way.
        for r in &primary {
            push_new(&mut to, &[], r);
        }
    }

    let mut cc = Vec::new();
    if scope == ReplyScope::All {
        let copied = parse_unfinished_address_list(original.to)
            .into_iter()
            .chain(parse_unfinished_address_list(original.cc));
        for r in copied.filter(|r| !own.contains(&r.email)) {
            push_new(&mut cc, &to, &r);
        }
    }

    ReplyRecipients {
        to: display(&to),
        cc: display(&cc),
    }
}

/// Add `r` to `list` unless it, or `other`, already has its address.
fn push_new(list: &mut Vec<Recipient>, other: &[Recipient], r: &Recipient) {
    let seen = |l: &[Recipient]| l.iter().any(|x| x.email.eq_ignore_ascii_case(&r.email));
    if !seen(list) && !seen(other) {
        list.push(r.clone());
    }
}

fn display(list: &[Recipient]) -> String {
    list.iter()
        .map(|r| format_address(r.name.as_deref(), &r.email))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(email: &str) -> Identity {
        Identity {
            id: email.into(),
            name: String::new(),
            email: email.into(),
            may_delete: false,
        }
    }

    fn original<'a>(from: &'a str, to: &'a str, cc: &'a str) -> Original<'a> {
        Original {
            from,
            to,
            cc,
            reply_to: None,
        }
    }

    fn reply(original: Original<'_>, scope: ReplyScope) -> (String, String) {
        let configured = ["me@home.test".to_string()];
        let identities = [identity("*@work.test")];
        let own = Own {
            configured: &configured,
            identities: &identities,
        };
        let r = recipients(original, scope, own);
        (r.to, r.cc)
    }

    #[test]
    fn reply_goes_to_the_author() {
        let o = original("Ann <ann@x.test>", "me@home.test, bob@x.test", "cat@x.test");
        assert_eq!(
            reply(o, ReplyScope::Sender),
            ("Ann <ann@x.test>".into(), String::new())
        );
    }

    #[test]
    fn reply_to_wins_over_from() {
        let o = Original {
            reply_to: Some("list@x.test"),
            ..original("ann@x.test", "list@x.test", "")
        };
        assert_eq!(reply(o, ReplyScope::Sender).0, "list@x.test");
        // An empty Reply-To is no Reply-To.
        let o = Original {
            reply_to: Some(""),
            ..o
        };
        assert_eq!(reply(o, ReplyScope::Sender).0, "ann@x.test");
    }

    #[test]
    fn reply_all_copies_everyone_but_you_once() {
        let o = original(
            "ann@x.test",
            "me@home.test, Bob <bob@x.test>, ANN@x.test",
            "bob@x.test, dev@work.test, Cat <cat@x.test>",
        );
        assert_eq!(
            reply(o, ReplyScope::All),
            (
                "ann@x.test".into(),
                "Bob <bob@x.test>, Cat <cat@x.test>".into()
            )
        );
    }

    #[test]
    fn reply_all_with_reply_to_keeps_the_list_out_of_cc() {
        let o = Original {
            reply_to: Some("list@x.test"),
            ..original("ann@x.test", "list@x.test", "bob@x.test")
        };
        assert_eq!(
            reply(o, ReplyScope::All),
            ("list@x.test".into(), "bob@x.test".into())
        );
    }

    #[test]
    fn replying_to_your_own_message_goes_to_its_recipients() {
        let o = original("me@home.test", "ann@x.test, bob@x.test", "cat@x.test");
        assert_eq!(
            reply(o, ReplyScope::Sender),
            ("ann@x.test, bob@x.test".into(), String::new())
        );
        assert_eq!(
            reply(o, ReplyScope::All),
            ("ann@x.test, bob@x.test".into(), "cat@x.test".into())
        );
    }

    #[test]
    fn a_note_to_yourself_replies_to_you() {
        let o = original("me@home.test", "me@home.test", "");
        assert_eq!(
            reply(o, ReplyScope::All),
            ("me@home.test".into(), String::new())
        );
    }
}
