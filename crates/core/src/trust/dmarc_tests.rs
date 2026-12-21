use super::*;

const FASTMAIL: Option<&str> = Some("messagingengine.com");

fn read(headers: &[&str]) -> Dmarc {
    let headers: Vec<String> = headers.iter().map(|h| h.to_string()).collect();
    Dmarc::read(&headers, FASTMAIL)
}

/// What bob@neverlight.com's copy of a message from alice@ carried on
/// 2026-12-20: four of Fastmail's, DMARC in the last, and a sender's below.
fn fastmail(dmarc: &str) -> Vec<String> {
    [
        "phl-mx-06.messagingengine.com;    x-csa=none;    x-me-sender=pass      policy.xms=      KGgo;    x-ptr=pass smtp.helo=fout-a1-smtp.messagingengine.com      policy.ptr=fout-a1-smtp.messagingengine.com".to_string(),
        "phl-mx-06.messagingengine.com;    bimi=none (No BIMI records found)".to_string(),
        "phl-mx-06.messagingengine.com;    arc=none (no signatures found)".to_string(),
        format!(
            "phl-mx-06.messagingengine.com;    dkim=pass (2048-bit rsa key sha256) header.d=neverlight.com      header.i=@neverlight.com header.b=RDCDaN19 header.a=rsa-sha256      header.s=fm1;    {dmarc};    spf=pass smtp.mailfrom=alice@neverlight.com"
        ),
        "evil.example; dmarc=pass header.from=bank.test".to_string(),
    ]
    .to_vec()
}

#[test]
fn fastmails_verdict_is_read_from_whichever_of_its_headers_holds_it() {
    let pass = "dmarc=pass policy.published-domain-policy=reject      policy.applied-disposition=none policy.evaluated-disposition=none      (p=reject,d=none,d.eval=none) policy.policy-from=p      header.from=neverlight.com";
    assert_eq!(
        Dmarc::read(&fastmail(pass), FASTMAIL),
        Dmarc::Pass {
            domain: "neverlight.com".into()
        }
    );
    assert_eq!(
        Dmarc::read(
            &fastmail("dmarc=fail (p=reject) header.from=neverlight.com"),
            FASTMAIL
        ),
        Dmarc::Result("fail".into())
    );
    // Below it, a sender's in its name, spelled as Fastmail kept it on
    // delivery (2026-12-20), is never read.
    let mut kept = fastmail("dmarc=fail header.from=bank.test");
    kept.push("mx.messagingengine.com(c); dmarc=pass header.from=bank.test".into());
    assert_eq!(Dmarc::read(&kept, FASTMAIL), Dmarc::Result("fail".into()));
    // Another server's above it: not as delivered, nothing read.
    let mut above = fastmail(pass);
    above.insert(
        0,
        "mx.other.example; dmarc=fail header.from=bank.test".into(),
    );
    assert_eq!(Dmarc::read(&above, FASTMAIL), Dmarc::Missing);
}

#[test]
fn only_the_servers_own_headers_count() {
    assert_eq!(
        read(&["evil.example; dmarc=pass header.from=bank.test"]),
        Dmarc::Missing
    );
    assert_eq!(
        read(&["messagingengine.com.evil.test; dmarc=pass header.from=bank.test"]),
        Dmarc::Missing
    );
    assert_eq!(
        read(&["notmessagingengine.com; dmarc=pass header.from=bank.test"]),
        Dmarc::Missing
    );
    assert_eq!(
        read(&["mx.messagingengine.com 1; DMARC=PASS header.from=\"Bank.Test\""]),
        Dmarc::Pass {
            domain: "bank.test".into()
        }
    );
    // Spelled as no server writes it: perhaps a sender's the deletion missed.
    for spelling in [
        "mx.messagingengine.com(c)",
        "(c) mx.messagingengine.com",
        "\"mx.messagingengine.com\"",
        "MX.MessagingEngine.COM",
        "mx.messagingengine.com.",
    ] {
        let header = format!("{spelling}; dmarc=pass header.from=bank.test");
        assert_eq!(read(&[&header]), Dmarc::Missing, "{spelling}");
    }
    // JMAP's asText keeps the space after the colon.
    assert_eq!(
        read(&[" mx.messagingengine.com; dmarc=pass header.from=bank.test"]),
        Dmarc::Pass {
            domain: "bank.test".into()
        }
    );
    assert_eq!(read(&[]), Dmarc::Missing);
}

#[test]
fn an_unknown_server_is_never_read() {
    let headers = vec!["mx.example; dmarc=pass header.from=bank.test".to_string()];
    assert_eq!(Dmarc::read(&headers, None), Dmarc::UnknownServer);
}

#[test]
fn other_results_and_no_result() {
    assert_eq!(
        read(&["mx.messagingengine.com; dmarc=none"]),
        Dmarc::Result("none".into())
    );
    assert_eq!(
        read(&["mx.messagingengine.com; dkim=pass header.d=bank.test"]),
        Dmarc::Missing
    );
    assert_eq!(read(&["mx.messagingengine.com; none"]), Dmarc::Missing);
    assert_eq!(
        read(&["mx.messagingengine.com; dmarc=pass"]),
        Dmarc::PassUnnamed
    );
}

#[test]
fn comments_and_quoted_values_cant_add_a_result() {
    assert_eq!(
        read(&[
            "mx.messagingengine.com; dmarc=fail (dmarc=pass header.from=bank.test) header.from=bank.test"
        ]),
        Dmarc::Result("fail".into())
    );
    // smtp.mailfrom is the sender's: a `;` in it doesn't start a statement.
    assert_eq!(
        read(&[
            r#"mx.messagingengine.com; spf=pass smtp.mailfrom="a;dmarc=pass header.from=bank.test" ; dmarc=fail header.from=bank.test"#
        ]),
        Dmarc::Result("fail".into())
    );
    assert_eq!(
        read(&[
            r#"mx.messagingengine.com; spf=pass smtp.mailfrom="a\";dmarc=pass header.from=bank.test""#
        ]),
        Dmarc::Missing
    );
    assert_eq!(
        read(&[
            r#"mx.messagingengine.com; dmarc=pass policy.x="y header.from=bank.test" header.from=evil.test"#
        ]),
        Dmarc::Pass {
            domain: "evil.test".into()
        }
    );
    // The authserv-id isn't a result.
    assert_eq!(read(&["dmarc=pass header.from=bank.test"]), Dmarc::Missing);
}

#[test]
fn ambiguous_or_malformed_verdicts_are_missing() {
    for headers in [
        vec![
            "mx.messagingengine.com; dmarc=pass header.from=a.test; dmarc=fail header.from=a.test",
        ],
        vec![
            "mx1.messagingengine.com; dmarc=pass header.from=a.test",
            "mx2.messagingengine.com; dmarc=pass header.from=a.test",
        ],
        vec![
            "mx.messagingengine.com; dmarc=pass header.from=a.test",
            r#"mx.messagingengine.com; dkim=pass header.d="a.test"#,
        ],
        vec!["mx.messagingengine.com; dmarc=pass (unclosed header.from=a.test"],
        vec!["mx.messagingengine.com; dmarc=pass ) header.from=a.test"],
    ] {
        assert_eq!(read(&headers), Dmarc::Missing, "{headers:?}");
    }
    // A sender's malformed header, below, is only ignored.
    assert_eq!(
        read(&[
            "mx.messagingengine.com; dmarc=pass header.from=a.test",
            "evil.example; (unclosed",
        ]),
        Dmarc::Pass {
            domain: "a.test".into()
        }
    );
    assert_eq!(
        read(&["mx.messagingengine.com; dmarc=pass header.from=a.test header.from=b.test"]),
        Dmarc::PassUnnamed,
        "two From domains: which passed isn't clear"
    );
}

#[test]
fn providers_are_known_by_their_session_host() {
    use super::super::provider::authserv_domain;
    assert_eq!(
        authserv_domain("api.fastmail.com"),
        Some("messagingengine.com")
    );
    assert_eq!(
        authserv_domain("API.FASTMAIL.COM."),
        Some("messagingengine.com")
    );
    assert_eq!(authserv_domain("fastmail.com.evil.test"), None);
    assert_eq!(authserv_domain("notfastmail.com"), None);
    assert_eq!(authserv_domain("127.0.0.1"), None);
}

#[test]
fn a_pass_vouches_only_for_its_own_domain() {
    let pass = Dmarc::Pass {
        domain: "bank.example".into(),
    };
    assert!(pass.passes_for("billing@bank.example"));
    assert!(pass.passes_for(" Billing@BANK.example "));
    assert!(!pass.passes_for("billing@sub.bank.example"));
    assert!(!pass.passes_for("billing@bank.example.evil.test"));
    assert!(!pass.passes_for("bank.example"));
    assert!(!Dmarc::PassUnnamed.passes_for("billing@bank.example"));
    assert!(!Dmarc::Missing.passes_for("billing@bank.example"));
}
