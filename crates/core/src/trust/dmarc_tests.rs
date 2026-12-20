use super::*;

#[test]
fn a_pass_names_its_from_domain() {
    let fastmail = "mx3.messagingengine.com; dkim=pass (2048-bit rsa key sha256) \
        header.d=example.com header.i=@example.com header.b=abc; \
        dmarc=pass policy.published-domain-policy=none (p=none,d=none,d.eval=none) \
        policy.policy-from=p header.from=Example.COM; spf=pass smtp.mailfrom=example.com";
    assert_eq!(
        Dmarc::parse(fastmail),
        Dmarc::Pass {
            domain: "example.com".into()
        }
    );
    assert_eq!(
        Dmarc::parse("mx.example.net 1; DMARC=PASS header.from=\"example.org\""),
        Dmarc::Pass {
            domain: "example.org".into()
        }
    );
}

#[test]
fn other_results_and_no_result() {
    assert_eq!(
        Dmarc::parse("mx; dmarc=fail (p=reject) header.from=example.com"),
        Dmarc::Result("fail".into())
    );
    assert_eq!(Dmarc::parse("mx; dmarc=none"), Dmarc::Result("none".into()));
    assert_eq!(
        Dmarc::parse("mx; dkim=pass header.d=example.com"),
        Dmarc::Missing
    );
    assert_eq!(Dmarc::parse("mx; none"), Dmarc::Missing);
    assert_eq!(Dmarc::parse(""), Dmarc::Missing);
    assert_eq!(Dmarc::parse("mx; dmarc=pass"), Dmarc::PassUnnamed);
}

#[test]
fn the_authserv_id_and_comments_are_never_results() {
    // A comment can't smuggle in a result, and the authserv-id isn't one.
    assert_eq!(
        Dmarc::parse(
            "dmarc=pass header.from=evil.test; dmarc=fail (dmarc=pass header.from=x.test)"
        ),
        Dmarc::Result("fail".into())
    );
    assert_eq!(
        Dmarc::parse("mx; spf=pass (nested (dmarc=pass; x) \\) still) smtp.mailfrom=a.test"),
        Dmarc::Missing
    );
}

#[test]
fn only_the_topmost_header_counts() {
    let headers = [
        "mx.mine; dmarc=fail header.from=example.com".to_string(),
        "mx.elsewhere; dmarc=pass header.from=example.com".to_string(),
    ];
    assert_eq!(Dmarc::from_headers(&headers), Dmarc::Result("fail".into()));
    assert_eq!(Dmarc::from_headers(&[]), Dmarc::Missing);
}

#[test]
fn a_quoted_value_cant_add_a_result() {
    // smtp.mailfrom is the sender's: a `;` in it doesn't start a statement.
    assert_eq!(
        Dmarc::parse(
            r#"mx.mine; spf=pass smtp.mailfrom="a;dmarc=pass header.from=bank.test" ; dmarc=fail header.from=bank.test"#
        ),
        Dmarc::Result("fail".into())
    );
    assert_eq!(
        Dmarc::parse(r#"mx.mine; spf=pass smtp.mailfrom="a; dmarc=pass header.from=bank.test""#),
        Dmarc::Missing
    );
    assert_eq!(
        Dmarc::parse(
            r#"mx.mine; dmarc=pass policy.x="y header.from=bank.test" header.from=evil.test"#
        ),
        Dmarc::Pass {
            domain: "evil.test".into()
        }
    );
    // Escapes stay inside their quoted string.
    assert_eq!(
        Dmarc::parse(r#"mx.mine; spf=pass smtp.mailfrom="a\";dmarc=pass header.from=bank.test""#),
        Dmarc::Missing
    );
}

#[test]
fn ambiguous_or_malformed_headers_are_missing() {
    for value in [
        "mx; dmarc=pass header.from=a.test; dmarc=fail header.from=a.test",
        "mx; dmarc=pass header.from=a.test; dmarc=pass header.from=a.test",
        r#"mx; dmarc=pass header.from="a.test"#,
        "mx; dmarc=pass (unclosed header.from=a.test",
        "mx; dmarc=pass ) header.from=a.test",
    ] {
        assert_eq!(Dmarc::parse(value), Dmarc::Missing, "{value}");
    }
    assert_eq!(
        Dmarc::parse("mx; dmarc=pass header.from=a.test header.from=b.test"),
        Dmarc::PassUnnamed,
        "two From domains: which passed isn't clear"
    );
}
