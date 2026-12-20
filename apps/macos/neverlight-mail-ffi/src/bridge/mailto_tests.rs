use super::*;

#[test]
fn a_link_fills_compose_and_names_what_it_leaves_out() {
    let FfiMailto::Compose {
        to,
        cc,
        bcc,
        subject,
        body,
        notice,
    } = ffi_parse_mailto(
        "mailto:a@example.com?cc=b@example.com&bcc=d@example.com&subject=Hi&body=x%0Ay&from=c@example.com".into(),
    )
    else {
        panic!("refused");
    };
    assert_eq!(
        (
            to.as_str(),
            cc.as_str(),
            bcc.as_str(),
            subject.as_str(),
            body.as_str()
        ),
        (
            "a@example.com",
            "b@example.com",
            "d@example.com",
            "Hi",
            "x\ny"
        )
    );
    assert_eq!(
        notice,
        "This mail link adds blind copies: d@example.com. Left out of the mail link: its from fields"
    );
}

#[test]
fn nothing_left_out_is_an_empty_notice() {
    let FfiMailto::Compose { notice, .. } = ffi_parse_mailto("mailto:a@example.com".into()) else {
        panic!("refused");
    };
    assert_eq!(notice, "");
}

#[test]
fn a_refusal_says_why() {
    let FfiMailto::Refused { why } =
        ffi_parse_mailto("mailto:a@example.com?subject=a%0D%0ABcc:x@y".into())
    else {
        panic!("accepted");
    };
    assert_eq!(why, "the link's subject has a control character");
}
