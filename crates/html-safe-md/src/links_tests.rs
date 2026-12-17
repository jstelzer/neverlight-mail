use super::*;

#[test]
fn a_refused_link_keeps_its_text() {
    assert_eq!(
        unlink_unfollowable("See [the **invoice**](smb://h/s) now."),
        "See the **invoice** now."
    );
    assert_eq!(unlink_unfollowable("At <smb://h/s>."), "At smb://h/s.");
    assert_eq!(unlink_unfollowable("[](file:///etc/hosts)!"), "!");
}

#[test]
fn web_and_mail_links_stay() {
    let md = "[shop](https://shop.example/) <mailto:a@example.com> [x](HTTP://h.example)";
    assert_eq!(unlink_unfollowable(md), md);
}

#[test]
fn a_reference_link_is_refused_by_its_target() {
    let md = "[the invoice][1]\n\n[1]: smb://h/s\n";
    let out = unlink_unfollowable(md);
    assert!(out.starts_with("the invoice\n"), "{out}");
}

/// Unlinking the inner link mustn't leave a link to it behind.
#[test]
fn brackets_left_behind_are_read_again() {
    let out = unlink_unfollowable("[a [b](smb://h/s)](file:///x)");
    for event in Parser::new(&out) {
        assert!(!matches!(event, Event::Start(Tag::Link { .. })), "{out}");
    }
}

/// Code isn't a link, and stays as written.
#[test]
fn code_is_left_alone() {
    let md = "`[x](smb://h/s)` and\n\n```\n<smb://h/s>\n```\n";
    assert_eq!(unlink_unfollowable(md), md);
}

#[test]
fn a_link_text_is_one_line() {
    assert_eq!(
        link_text_one_line("See what's new.&#10;&#10;Check it out.&#10;&#10;  &#10; "),
        "See what's new. Check it out."
    );
    assert_eq!(link_text_one_line("  a\n\tb  "), "a b");
    // A sender's own `&#10;` is escaped, and stays.
    assert_eq!(link_text_one_line("x \\&#10; y"), "x \\&#10; y");
    assert_eq!(link_text_one_line("\\*not\\* bold"), "\\*not\\* bold");
    assert_eq!(link_text_one_line("&#10;"), "");
}
