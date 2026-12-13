use super::*;

fn masked(id: &str, site: Option<&str>, state: MaskedState) -> MaskedEmail {
    MaskedEmail {
        id: id.into(),
        email: format!("{id}@fm.com"),
        state,
        for_domain: site.map(|s| format!("https://{s}")),
        description: String::new(),
        created_by: String::new(),
        created_at: None,
        last_message_at: None,
    }
}

#[test]
fn what_still_gets_mail_comes_first_then_disabled_then_deleted() {
    let list = vec![
        masked("gone", Some("old.example"), MaskedState::Deleted),
        masked("off", Some("a.example"), MaskedState::Disabled),
        masked("shop", Some("shop.example"), MaskedState::Enabled),
        masked("new", Some("bank.example"), MaskedState::Pending),
    ];
    let ids: Vec<&str> = rows(&list).iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["new", "shop", "off", "gone"]);
}

#[test]
fn a_message_line_names_the_site_and_what_happens_to_its_mail() {
    let off = masked("off", Some("a.example"), MaskedState::Disabled);
    assert_eq!(
        sent_to_line(&off),
        "Your masked address for a.example (off: mail goes to trash)"
    );
    let bare = masked("b", None, MaskedState::Enabled);
    assert_eq!(
        sent_to_line(&bare),
        "Your masked address for no site given (on)"
    );
}

#[test]
fn the_header_offers_the_list_or_the_sign_in_and_nothing_else() {
    assert!(MaskedEmails::Known(Vec::new()).shown());
    assert!(MaskedEmails::SignInAgain.shown());
    assert!(!MaskedEmails::NotOffered.shown());
    assert!(!MaskedEmails::Unknown.shown());
}

#[test]
fn a_reauth_is_for_an_expired_sign_in_unless_masked_email_asked() {
    assert_eq!(ReauthReason::default(), ReauthReason::Expired);
}
