use super::*;

fn list() -> Vec<TrustedSender> {
    let mut list = Vec::new();
    trust(&mut list, "News@Example.com", TrustLevel::Original);
    trust(&mut list, "art@gallery.test", TrustLevel::OriginalAndRemote);
    list
}

fn original(from: &[&str], dmarc: Dmarc) -> Original {
    Original {
        html: "<p>x</p>".into(),
        parts: vec![],
        links: vec![],
        from: from.iter().map(|s| s.to_string()).collect(),
        dmarc,
    }
}

fn pass(domain: &str) -> Dmarc {
    Dmarc::Pass {
        domain: domain.into(),
    }
}

#[test]
fn only_the_exact_address_is_trusted() {
    let list = list();
    assert_eq!(
        level_for(&list, "The News <news@example.com>"),
        Some(TrustLevel::Original)
    );
    assert_eq!(
        level_for(&list, "ART@gallery.test"),
        Some(TrustLevel::OriginalAndRemote)
    );
    assert_eq!(
        level_for(&list, "other@example.com"),
        None,
        "not the domain"
    );
    assert_eq!(level_for(&list, "news@example.com.evil.test"), None);
    assert_eq!(
        level_for(&list, "news@example.com, art@gallery.test"),
        None,
        "one sender only"
    );
    assert_eq!(level_for(&list, ""), None);
}

#[test]
fn trusting_again_replaces_and_untrust_removes() {
    let mut list = list();
    trust(&mut list, "news@example.com", TrustLevel::OriginalAndRemote);
    assert_eq!(list.len(), 2);
    assert_eq!(
        level_for(&list, "news@example.com"),
        Some(TrustLevel::OriginalAndRemote)
    );
    untrust(&mut list, " NEWS@example.com ");
    assert_eq!(level_for(&list, "news@example.com"), None);
    assert_eq!(list.len(), 1);
}

#[test]
fn a_pass_for_the_from_domain_shows_it_at_its_level() {
    let list = list();
    assert_eq!(
        decide(&list, &original(&["news@example.com"], pass("example.com"))),
        Some(Decision::Show(TrustLevel::Original))
    );
    assert_eq!(
        decide(
            &list,
            &original(&["art@gallery.test"], pass("gallery.test"))
        ),
        Some(Decision::Show(TrustLevel::OriginalAndRemote))
    );
}

#[test]
fn anything_short_of_that_asks_and_says_why() {
    let list = list();
    let from = ["news@example.com"];
    for (dmarc, why) in [
        (Dmarc::Missing, Untrusted::Unchecked),
        (
            Dmarc::Result("fail".into()),
            Untrusted::Failed("fail".into()),
        ),
        (pass("evil.test"), Untrusted::OtherDomain),
        (Dmarc::PassUnnamed, Untrusted::OtherDomain),
        (Dmarc::UnknownServer, Untrusted::UnknownServer),
    ] {
        assert_eq!(
            decide(&list, &original(&from, dmarc)),
            Some(Decision::Ask(why))
        );
    }
    assert_eq!(
        decide(
            &list,
            &original(&["news@example.com", "x@example.com"], pass("example.com"))
        ),
        Some(Decision::Ask(Untrusted::NotOneSender))
    );
    assert!(
        Untrusted::Failed("fail".into())
            .message()
            .ends_with("its sender check (DMARC) gave \"fail\"")
    );
}

#[test]
fn an_untrusted_sender_is_no_decision() {
    assert_eq!(
        decide(&list(), &original(&["x@example.com"], pass("example.com"))),
        None
    );
    assert_eq!(decide(&list(), &original(&[], Dmarc::Missing)), None);
}

#[test]
fn a_list_reads_back_and_garbage_trusts_no_one() {
    let list = list();
    assert_eq!(decode(&encode(&list)), list);
    for garbled in [
        "",
        "not json",
        "{}",
        r#"[{"address":"a@b.test","level":"everything"}]"#,
    ] {
        assert!(decode(garbled).is_empty(), "{garbled}");
    }
}
