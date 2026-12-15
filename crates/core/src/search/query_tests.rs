use jiff::tz::TimeZone;

use super::*;

fn parse(input: &str) -> Vec<Term> {
    SearchQuery::parse_in(input, &TimeZone::UTC).terms
}

fn include(kind: TermKind) -> Term {
    Term {
        polarity: Polarity::Include,
        kind,
    }
}

fn exclude(kind: TermKind) -> Term {
    Term {
        polarity: Polarity::Exclude,
        kind,
    }
}

fn word(value: &str) -> Text {
    Text {
        value: value.into(),
        form: TextForm::Word,
    }
}

fn phrase(value: &str) -> Text {
    Text {
        value: value.into(),
        form: TextForm::Phrase,
    }
}

fn day(value: &str) -> Timestamp {
    format!("{value}T00:00:00Z").parse().expect("timestamp")
}

#[test]
fn words_are_separate_terms() {
    assert_eq!(
        parse("  quarterly   budget "),
        vec![
            include(TermKind::Text(word("quarterly"))),
            include(TermKind::Text(word("budget"))),
        ]
    );
}

#[test]
fn a_quoted_phrase_is_one_term() {
    assert_eq!(
        parse("\"q3 plan\" review"),
        vec![
            include(TermKind::Text(phrase("q3 plan"))),
            include(TermKind::Text(word("review"))),
        ]
    );
}

#[test]
fn an_unclosed_quote_runs_to_the_end() {
    assert_eq!(
        parse("\"q3 pla"),
        vec![include(TermKind::Text(phrase("q3 pla")))]
    );
}

#[test]
fn field_operators_take_a_word_or_a_phrase() {
    assert_eq!(
        parse("from:alice to:bob@example.com cc:carol subject:\"q3 plan\""),
        vec![
            include(TermKind::Field(Field::From, word("alice"))),
            include(TermKind::Field(Field::To, word("bob@example.com"))),
            include(TermKind::Field(Field::Cc, word("carol"))),
            include(TermKind::Field(Field::Subject, phrase("q3 plan"))),
        ]
    );
}

#[test]
fn operator_names_ignore_case() {
    assert_eq!(
        parse("FROM:alice Is:Unread"),
        vec![
            include(TermKind::Field(Field::From, word("alice"))),
            exclude(TermKind::Keyword(Keyword::Seen)),
        ]
    );
}

#[test]
fn a_minus_excludes_any_term() {
    assert_eq!(
        parse("-newsletter -\"daily digest\" -from:noreply -has:attachment"),
        vec![
            exclude(TermKind::Text(word("newsletter"))),
            exclude(TermKind::Text(phrase("daily digest"))),
            exclude(TermKind::Field(Field::From, word("noreply"))),
            exclude(TermKind::HasAttachment),
        ]
    );
}

#[test]
fn a_hyphen_inside_a_word_is_part_of_it() {
    assert_eq!(
        parse("neverlight-mail-core"),
        vec![include(TermKind::Text(word("neverlight-mail-core")))]
    );
}

#[test]
fn is_unread_is_not_seen_and_its_negation_is_seen() {
    assert_eq!(
        parse("is:unread -is:unread is:read is:starred is:flagged"),
        vec![
            exclude(TermKind::Keyword(Keyword::Seen)),
            include(TermKind::Keyword(Keyword::Seen)),
            include(TermKind::Keyword(Keyword::Seen)),
            include(TermKind::Keyword(Keyword::Flagged)),
            include(TermKind::Keyword(Keyword::Flagged)),
        ]
    );
}

#[test]
fn in_names_a_folder_as_typed() {
    assert_eq!(
        parse("in:inbox in:\"Sent Items\""),
        vec![
            include(TermKind::Folder("inbox".into())),
            include(TermKind::Folder("Sent Items".into())),
        ]
    );
}

#[test]
fn dates_are_the_start_of_the_day_in_the_time_zone() {
    assert_eq!(
        parse("after:2026-03-01 before:2026/04/01"),
        vec![
            include(TermKind::After(day("2026-03-01"))),
            include(TermKind::Before(day("2026-04-01"))),
        ]
    );
    let new_york = TimeZone::get("America/New_York").expect("tz");
    assert_eq!(
        SearchQuery::parse_in("before:2026-01-15", &new_york).terms,
        vec![include(TermKind::Before(
            "2026-01-15T05:00:00Z".parse().expect("timestamp")
        ))]
    );
}

#[test]
fn an_operator_value_it_does_not_take_is_searched_as_a_word() {
    assert_eq!(
        parse("is:important before:soon has:pdf"),
        vec![
            include(TermKind::Text(word("is:important"))),
            include(TermKind::Text(word("before:soon"))),
            include(TermKind::Text(word("has:pdf"))),
        ]
    );
}

#[test]
fn an_unknown_key_is_part_of_the_word() {
    assert_eq!(
        parse("https://example.com re:invoice"),
        vec![
            include(TermKind::Text(word("https://example.com"))),
            include(TermKind::Text(word("re:invoice"))),
        ]
    );
}

#[test]
fn an_operator_still_being_typed_is_ignored() {
    assert_eq!(
        parse("budget from:"),
        vec![include(TermKind::Text(word("budget")))]
    );
}

#[test]
fn nothing_to_search_for_is_empty() {
    for input in ["", "   ", "-", "\"\"", "from:", "...", "- \" \""] {
        assert!(
            SearchQuery::parse_in(input, &TimeZone::UTC).is_empty(),
            "{input:?} should be empty"
        );
    }
}

#[test]
fn in_all_is_the_scope_not_a_folder() {
    let query = SearchQuery::parse_in("in:all invoice", &TimeZone::UTC);
    assert_eq!(query.scope(), SearchScope::AllAccounts);
    assert_eq!(query.terms, vec![include(TermKind::Text(word("invoice")))]);

    let one = SearchQuery::parse_in("in:inbox invoice", &TimeZone::UTC);
    assert_eq!(one.scope(), SearchScope::Account);
    assert_eq!(
        SearchQuery::parse_in("IN:ALL x", &TimeZone::UTC).scope(),
        SearchScope::AllAccounts
    );
}

#[test]
fn in_all_with_a_folder_keeps_the_folder() {
    let query = SearchQuery::parse_in("in:all in:inbox", &TimeZone::UTC);
    assert_eq!(query.scope(), SearchScope::AllAccounts);
    assert_eq!(query.terms, vec![include(TermKind::Folder("inbox".into()))]);
}

#[test]
fn in_all_alone_is_nothing_to_search_and_minus_in_all_is_a_word() {
    assert!(SearchQuery::parse_in("in:all", &TimeZone::UTC).is_empty());
    let query = SearchQuery::parse_in("-in:all", &TimeZone::UTC);
    assert_eq!(query.scope(), SearchScope::Account);
    assert_eq!(query.terms, vec![exclude(TermKind::Text(word("in:all")))]);
}

#[test]
fn in_all_asks_every_account() {
    let accounts = ["a", "b"];
    let one = SearchQuery::parse_in("budget", &TimeZone::UTC);
    assert_eq!(one.accounts("b", &accounts), vec!["b"]);
    let all = SearchQuery::parse_in("in:all budget", &TimeZone::UTC);
    assert_eq!(all.accounts("b", &accounts), vec!["a", "b"]);
}
