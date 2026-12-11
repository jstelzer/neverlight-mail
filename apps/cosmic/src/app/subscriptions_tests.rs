use super::*;
use cosmic::iced::keyboard::{Key, Modifiers};

fn key(c: &str) -> Key {
    Key::Character(c.into())
}

#[test]
fn the_keys_match_the_tui() {
    let none = Modifiers::empty();
    assert!(matches!(
        shortcut(&key("a"), none),
        Some(Message::Triage(Triage::Archive))
    ));
    assert!(matches!(
        shortcut(&key("d"), none),
        Some(Message::Triage(Triage::Delete))
    ));
    assert!(matches!(
        shortcut(&key("s"), none),
        Some(Message::Triage(Triage::Star))
    ));
    assert!(matches!(
        shortcut(&key("R"), Modifiers::SHIFT),
        Some(Message::Triage(Triage::Read))
    ));
    assert!(matches!(
        shortcut(&key("r"), none),
        Some(Message::ComposeReply(ReplyScope::Sender))
    ));
    assert!(matches!(
        shortcut(&key("g"), none),
        Some(Message::ComposeReply(ReplyScope::All))
    ));
    assert!(matches!(
        shortcut(&key("?"), Modifiers::SHIFT),
        Some(Message::ToggleKeyHelp)
    ));
}

#[test]
fn keys_held_with_ctrl_alt_or_super_are_the_systems() {
    for held in [Modifiers::CTRL, Modifiers::ALT, Modifiers::LOGO] {
        assert!(shortcut(&key("a"), held).is_none());
        assert!(shortcut(&key("d"), held).is_none());
    }
}

#[test]
fn every_listed_key_is_described() {
    assert!(
        KEYS.iter()
            .all(|(key, action)| !key.is_empty() && !action.is_empty())
    );
}
