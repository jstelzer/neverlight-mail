use rusqlite::Connection;

use super::*;
use crate::engine::models::Folder;
use crate::engine::store::folder_queries::do_save_folders;
use crate::engine::store::message_queries::do_save_messages;
use crate::engine::store::schema::migrated_in_memory;
use crate::engine::store::test_support::sample_message;

fn inbox() -> Folder {
    Folder {
        parent_id: None,
        rights: Default::default(),
        name: "Inbox".into(),
        path: "Inbox".into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: "mb1".into(),
        role: Some("inbox".into()),
        sort_order: 0,
    }
}

/// Account `a`'s cached subjects, each its own message.
fn cache(subjects: &[&str]) -> Connection {
    let conn = migrated_in_memory();
    do_save_folders(&conn, "a", &[inbox()]).expect("folders");
    let messages: Vec<_> = subjects
        .iter()
        .enumerate()
        .map(|(i, subject)| sample_message(&format!("e{i}"), "mb1", subject))
        .collect();
    do_save_messages(&conn, "a", &messages).expect("messages");
    conn
}

fn suggest(conn: &Connection, input: &str) -> Option<String> {
    do_suggest(conn, "a", input)
        .expect("suggest")
        .map(|s| s.query)
}

#[test]
fn a_misspelled_word_gets_the_closest() {
    let conn = cache(&["Quarterly budget review", "Cabin keys"]);
    assert_eq!(suggest(&conn, "budjet"), Some("budget".into()));
    let full = do_suggest(&conn, "a", "bugdet").expect("suggest");
    assert_eq!(
        full,
        Some(Suggestion {
            query: "budget".into(),
            corrected: vec![Correction {
                typed: "bugdet".into(),
                suggested: "budget".into()
            }],
        })
    );
}

#[test]
fn operators_and_other_words_are_kept() {
    let conn = cache(&["Quarterly budget review"]);
    assert_eq!(
        suggest(&conn, "quarterly budjet is:unread"),
        Some("quarterly budget is:unread".into())
    );
    assert_eq!(
        suggest(&conn, "subject:reveiw"),
        Some("subject:review".into())
    );
}

#[test]
fn a_word_with_another_first_letter_is_found_too() {
    let conn = cache(&["Quarterly budget review"]);
    assert_eq!(suggest(&conn, "vudget"), Some("budget".into()));
}

#[test]
fn the_word_in_more_messages_wins() {
    let conn = cache(&["budget", "budget again", "budge"]);
    // "budgt" is one from both; budget is in two messages.
    assert_eq!(suggest(&conn, "budgt"), Some("budget".into()));
}

#[test]
fn accents_and_case_are_folded_first() {
    let conn = cache(&["Résumé attached"]);
    // "RÉSUMÉ" is found as typed: nothing to suggest.
    assert_eq!(suggest(&conn, "RÉSUMÉ"), None);
    assert_eq!(suggest(&conn, "Résumee"), Some("resume".into()));
}

#[test]
fn nothing_is_suggested_for_a_word_that_is_found() {
    let conn = cache(&["Quarterly budget review"]);
    assert_eq!(suggest(&conn, "budget"), None);
    assert_eq!(suggest(&conn, "budg"), None, "a prefix still being typed");
}

#[test]
fn short_far_excluded_and_quoted_words_are_left_alone() {
    let conn = cache(&["Quarterly budget review"]);
    assert_eq!(suggest(&conn, "bu"), None, "too short");
    assert_eq!(suggest(&conn, "xylophone"), None, "nothing close");
    assert_eq!(suggest(&conn, "-budjet"), None, "excluded");
    assert_eq!(suggest(&conn, "\"budjet review\""), None, "a phrase");
}

#[test]
fn a_suggestion_must_find_something_in_the_account() {
    let conn = cache(&["Quarterly budget review"]);
    let mut other = sample_message("b1", "mb1", "cabin keys");
    other.account_id = "b".into();
    do_save_folders(&conn, "b", &[inbox()]).expect("b's folders");
    do_save_messages(&conn, "b", &[other]).expect("b's mail");
    // "cabn" is close to b's "cabin", which a's search doesn't find.
    assert_eq!(suggest(&conn, "cabn"), None);
    // Each word corrected, the whole must still match.
    assert_eq!(suggest(&conn, "budjet cabn"), None);
}
