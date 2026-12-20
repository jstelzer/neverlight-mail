use super::*;

fn ok(link: &str) -> MailtoRequest {
    parse(link).unwrap_or_else(|e| panic!("{link}: {e}"))
}

#[test]
fn links_that_parse() {
    // (link, to, cc, bcc, subject, body)
    let cases = [
        ("mailto:a@example.com", "a@example.com", "", "", "", ""),
        ("MAILTO:a@example.com", "a@example.com", "", "", "", ""),
        ("mailto:", "", "", "", "", ""),
        (
            "mailto:a@example.com,b@example.com",
            "a@example.com, b@example.com",
            "",
            "",
            "",
            "",
        ),
        (
            "mailto:?to=a@example.com&to=b@example.com",
            "a@example.com, b@example.com",
            "",
            "",
            "",
            "",
        ),
        (
            "mailto:a@example.com?cc=c@example.com&cc=d@example.com&bcc=e@example.com",
            "a@example.com",
            "c@example.com, d@example.com",
            "e@example.com",
            "",
            "",
        ),
        // A literal plus is a plus, in an address and in text.
        (
            "mailto:me+tag@example.com?subject=1+1",
            "me+tag@example.com",
            "",
            "",
            "1+1",
            "",
        ),
        // Percent-encoded UTF-8, and a named address.
        (
            "mailto:%22Ren%C3%A9e%20M%22%20%3Cr@example.com%3E?subject=Caf%C3%A9%20%E2%98%95",
            "Renée M <r@example.com>",
            "",
            "",
            "Café ☕",
            "",
        ),
        // Line breaks in the body, CRLF as LF; tabs stay.
        (
            "mailto:a@example.com?body=one%0D%0Atwo%0Athree%09x",
            "a@example.com",
            "",
            "",
            "",
            "one\ntwo\nthree\tx",
        ),
        // Field names in any case; the first subject and body count.
        (
            "mailto:a@example.com?SUBJECT=first&subject=second&Body=b1&body=b2",
            "a@example.com",
            "",
            "",
            "first",
            "b1",
        ),
        // The fragment is ignored; empty fields are skipped.
        (
            "mailto:a@example.com?&subject=hi&#frag",
            "a@example.com",
            "",
            "",
            "hi",
            "",
        ),
        ("  mailto:a@example.com \n", "a@example.com", "", "", "", ""),
    ];
    for (link, to, cc, bcc, subject, body) in cases {
        let got = ok(link);
        assert_eq!(
            (
                got.to.as_str(),
                got.cc.as_str(),
                got.bcc.as_str(),
                got.subject.as_str(),
                got.body.as_str()
            ),
            (to, cc, bcc, subject, body),
            "{link}"
        );
    }
}

#[test]
fn links_that_are_refused() {
    let cases = [
        ("https://example.com", MailtoError::NotMailto),
        ("mail:a@example.com", MailtoError::NotMailto),
        ("", MailtoError::NotMailto),
        ("mailto:a@example.com?subject=%zz", MailtoError::BadEscape),
        ("mailto:a@example.com?subject=50%", MailtoError::BadEscape),
        ("mailto:a@example.com?subject=%4", MailtoError::BadEscape),
        ("mailto:a@example.com?subject=%FF%FE", MailtoError::NotUtf8),
        (
            "mailto:a@example.com?subject=hi%0D%0ABcc:%20x@evil.example",
            MailtoError::ControlCharacter("subject".into()),
        ),
        (
            "mailto:a@example.com%0D%0ABcc:x@evil.example",
            MailtoError::ControlCharacter("to".into()),
        ),
        (
            "mailto:a@example.com?cc=c@example.com%0Ax",
            MailtoError::ControlCharacter("cc".into()),
        ),
        (
            "mailto:a@example.com?body=x%00y",
            MailtoError::ControlCharacter("body".into()),
        ),
        (
            "mailto:a@example.com?body=x%1By",
            MailtoError::ControlCharacter("body".into()),
        ),
    ];
    for (link, want) in cases {
        assert_eq!(parse(link), Err(want), "{link}");
    }
}

#[test]
fn mail_links_are_told_from_others() {
    assert!(is_mailto("mailto:a@example.com"));
    assert!(is_mailto(" MailTo:"));
    assert!(!is_mailto("https://example.com"));
    assert!(!is_mailto("mail"));
    assert!(!is_mailto("é"));
}

#[test]
fn a_bad_address_names_its_field() {
    let Err(MailtoError::BadAddress(field, _)) = parse("mailto:a@example.com?cc=not-an-address")
    else {
        panic!("expected a bad cc");
    };
    assert_eq!(field, "cc");
    assert!(matches!(
        parse("mailto:nobody"),
        Err(MailtoError::BadAddress(field, _)) if field == "to"
    ));
}

#[test]
fn a_long_link_is_refused() {
    let link = format!("mailto:a@example.com?body={}", "x".repeat(MAX_LEN));
    assert_eq!(parse(&link), Err(MailtoError::TooLong));
}

#[test]
fn other_fields_are_left_out_and_named() {
    let got = ok(
        "mailto:a@example.com?from=boss@example.com&In-Reply-To=%3Cx@y%3E\
         &attachment=/etc/passwd&from=again@example.com&subject=s&subject=t&flag",
    );
    assert_eq!(got.to, "a@example.com");
    assert_eq!(got.subject, "s");
    assert_eq!(
        got.left_out,
        ["from", "in-reply-to", "attachment", "subject", "flag"]
    );
    assert_eq!(
        got.notice().as_deref(),
        Some("Left out of the mail link: its from, in-reply-to, attachment, subject, flag fields")
    );
}

#[test]
fn bcc_is_taken_and_always_noticed() {
    assert_eq!(ok("mailto:a@example.com?subject=hi").notice(), None);
    let got = ok("mailto:a@example.com?bcc=b@example.com&x-mailer=y");
    assert_eq!(got.bcc, "b@example.com");
    assert_eq!(
        got.notice().as_deref(),
        Some(
            "This mail link adds blind copies: b@example.com. \
             Left out of the mail link: its x-mailer fields"
        )
    );
    assert_eq!(
        ok("mailto:?bcc=b@example.com").notice().as_deref(),
        Some("This mail link adds blind copies: b@example.com"),
        "a hidden recipient is said even with nothing left out"
    );
}
