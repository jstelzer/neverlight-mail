use serde_json::json;

use super::*;
use crate::engine::capabilities::CapabilityAccounts;
use crate::engine::session::JmapSession;
use crate::fake_jmap::FakeJmap;

/// A client for `fake` whose session offers Masked Email in account `me`.
fn offering(fake: &FakeJmap) -> JmapClient {
    let session = JmapSession {
        capability_accounts: CapabilityAccounts {
            masked_email: Some("me".into()),
            ..CapabilityAccounts::default()
        },
        ..JmapSession::for_test(fake.base())
    };
    crate::test_http::client(fake.base(), session)
}

fn masked(id: &str, email: &str) -> MaskedEmail {
    MaskedEmail {
        id: id.into(),
        email: email.into(),
        state: MaskedState::Enabled,
        for_domain: None,
        description: String::new(),
        created_by: String::new(),
        created_at: None,
        last_message_at: None,
    }
}

fn oauth(scope: Option<&str>) -> AuthMethod {
    AuthMethod::OAuth {
        issuer: "https://auth.example".into(),
        client_id: "c".into(),
        token_endpoint: "https://auth.example/token".into(),
        refresh_token: "r".into(),
        access_token: None,
        resource: "https://example.com".into(),
        scope: scope.map(str::to_owned),
    }
}

#[test]
fn every_state_reads_back_as_itself() {
    for state in [
        MaskedState::Pending,
        MaskedState::Enabled,
        MaskedState::Disabled,
        MaskedState::Deleted,
    ] {
        assert_eq!(MaskedState::parse(state.as_str()), Some(state));
    }
    assert_eq!(MaskedState::parse("archived"), None);
}

#[test]
fn an_address_is_called_by_its_site_else_its_description() {
    let mut m = masked("1", "x@fastmail.com");
    assert_eq!(m.site(), None);
    m.description = "  Newsletter ".into();
    assert_eq!(m.site(), Some("Newsletter"));
    m.for_domain = Some("https://shop.example.com/".into());
    assert_eq!(m.site(), Some("shop.example.com"));
}

#[test]
fn what_fastmail_sends_parses() {
    // Shaped as Fastmail answers MaskedEmail/get.
    let m = parse(&json!({
        "id": "masked-1",
        "email": "tidy.owl1234@fastmail.com",
        "state": "disabled",
        "forDomain": "https://shop.example.com",
        "description": "",
        "createdBy": "1Password",
        "url": null,
        "emailPrefix": "",
        "createdAt": "2026-10-01T12:00:00Z",
        "lastMessageAt": null,
    }))
    .expect("parse");
    assert_eq!(m.state, MaskedState::Disabled);
    assert_eq!(m.for_domain.as_deref(), Some("https://shop.example.com"));
    assert_eq!(m.created_by, "1Password");
    assert_eq!(m.created_at, Some("2026-10-01T12:00:00Z".parse().unwrap()));
    assert_eq!(m.last_message_at, None);
}

#[test]
fn an_unknown_state_or_a_missing_address_is_a_protocol_error() {
    let e = parse(&json!({ "id": "1", "email": "a@b", "state": "archived" })).unwrap_err();
    assert!(matches!(e, JmapError::Protocol(_)), "{e}");
    let e = parse(&json!({ "id": "1", "state": "enabled" })).unwrap_err();
    assert!(matches!(e, JmapError::Protocol(_)), "{e}");
}

#[test]
fn a_message_to_a_masked_address_finds_it_in_to_or_cc_in_any_case() {
    let list = [
        masked("1", "tidy.owl1234@fastmail.com"),
        masked("2", "brave.fox5678@fastmail.com"),
    ];
    let found = |to: &str, cc: &str| sent_to(&list, to, cc).map(|m| m.id.as_str());
    assert_eq!(found("Me <Tidy.Owl1234@Fastmail.com>", ""), Some("1"));
    assert_eq!(
        found("someone@example.com", "brave.fox5678@fastmail.com"),
        Some("2")
    );
    assert_eq!(found("someone@example.com", ""), None);
    assert_eq!(found("", ""), None);
}

#[tokio::test]
async fn without_the_capability_nothing_is_sent() {
    let fake = FakeJmap::start().await;
    let client = fake.client();
    assert_eq!(list(&client).await.expect("list"), None);
    assert!(matches!(
        set_state(&client, "1", MaskedState::Disabled).await,
        Err(MaskedEmailError::NotOffered)
    ));
    let new = NewMaskedEmail {
        for_domain: "https://example.com".into(),
        description: String::new(),
        state: MaskedState::Pending,
    };
    assert!(matches!(
        create(&client, &new).await,
        Err(MaskedEmailError::NotOffered)
    ));
    assert!(fake.requests().is_empty());
}

#[tokio::test]
async fn the_list_is_read_whole_from_its_account() {
    let fake = FakeJmap::start().await;
    fake.on("MaskedEmail/get", |_| {
        json!({ "list": [
            { "id": "1", "email": "tidy.owl1234@fastmail.com", "state": "enabled" },
            { "id": "2", "email": "brave.fox5678@fastmail.com", "state": "pending" },
        ], "notFound": [] })
    });
    let got = list(&offering(&fake))
        .await
        .expect("list")
        .expect("offered");
    assert_eq!(got.len(), 2);
    assert_eq!(got[1].state, MaskedState::Pending);
    let args = &fake.args("MaskedEmail/get")[0];
    assert_eq!(args["accountId"], "me");
    assert_eq!(args["ids"], Value::Null);
}

#[tokio::test]
async fn disabling_sends_only_the_state() {
    let fake = FakeJmap::start().await;
    fake.on("MaskedEmail/set", |_| json!({ "updated": { "1": null } }));
    set_state(&offering(&fake), "1", MaskedState::Disabled)
        .await
        .expect("set");
    let args = &fake.args("MaskedEmail/set")[0];
    assert_eq!(args["accountId"], "me");
    assert_eq!(args["update"], json!({ "1": { "state": "disabled" } }));
}

#[tokio::test]
async fn the_servers_refusal_is_its_set_error() {
    let fake = FakeJmap::start().await;
    fake.on(
        "MaskedEmail/set",
        |_| json!({ "notUpdated": { "1": { "type": "notFound" } } }),
    );
    let e = set_state(&offering(&fake), "1", MaskedState::Deleted)
        .await
        .unwrap_err();
    assert!(
        matches!(e, MaskedEmailError::Server(JmapError::SetFailed { .. })),
        "{e}"
    );
}

#[tokio::test]
async fn a_new_address_is_what_was_sent_with_what_the_server_set() {
    let fake = FakeJmap::start().await;
    fake.on("MaskedEmail/set", |_| {
        json!({ "created": { "new": {
            "id": "9", "email": "quiet.elk4321@fastmail.com",
            "createdAt": "2026-12-13T10:00:00Z", "createdBy": "neverlight-mail",
        }}})
    });
    let new = NewMaskedEmail {
        for_domain: "https://shop.example.com".into(),
        description: "Shop".into(),
        state: MaskedState::Enabled,
    };
    let made = create(&offering(&fake), &new).await.expect("create");
    assert_eq!(made.email, "quiet.elk4321@fastmail.com");
    assert_eq!(made.state, MaskedState::Enabled);
    assert_eq!(made.site(), Some("shop.example.com"));
    assert_eq!(made.description, "Shop");
    let sent = &fake.args("MaskedEmail/set")[0]["create"]["new"];
    assert_eq!(sent["forDomain"], "https://shop.example.com");
    assert_eq!(sent["state"], "enabled");
}

#[tokio::test]
async fn only_an_oauth_account_from_before_scopes_were_kept_is_offered_a_new_sign_in() {
    let fake = FakeJmap::start().await;
    let without = fake.client();
    assert_eq!(
        access(&oauth(None), &without),
        MaskedEmailAccess::SignInAgain
    );
    // Signed in since: asked for it, and wasn't granted it.
    assert_eq!(
        access(&oauth(Some("urn:ietf:params:oauth:scope:mail")), &without),
        MaskedEmailAccess::NotOffered
    );
    let token = AuthMethod::AppPassword { token: "t".into() };
    assert_eq!(access(&token, &without), MaskedEmailAccess::NotOffered);
    assert_eq!(
        access(&oauth(None), &offering(&fake)),
        MaskedEmailAccess::Offered
    );
}

#[test]
fn a_typed_site_becomes_its_origin() {
    let origin = |site: &str| NewMaskedEmail::for_site(site, "").map(|n| n.for_domain);
    assert_eq!(origin("example.com"), Ok("https://example.com".into()));
    assert_eq!(
        origin("  Shop.Example.com  "),
        Ok("https://shop.example.com".into())
    );
    assert_eq!(
        origin("https://shop.example.com/sign-up?ref=x#top"),
        Ok("https://shop.example.com".into())
    );
    assert_eq!(
        origin("http://intranet.example:8080/x"),
        Ok("http://intranet.example:8080".into())
    );
    assert_eq!(
        origin("bücher.example"),
        Ok("https://bücher.example".into())
    );
}

#[test]
fn what_isnt_a_site_is_refused_and_a_note_alone_is_enough() {
    for bad in [
        "localhost",
        "two words.com",
        "ftp://example.com",
        "user@example.com",
        "-x.com",
        "a..com",
    ] {
        assert_eq!(
            NewMaskedEmail::for_site(bad, "").map(|n| n.for_domain),
            Err(BadSite::NotASite(bad.into())),
            "{bad}"
        );
    }
    assert_eq!(
        NewMaskedEmail::for_site(" ", " ").map(|n| n.for_domain),
        Err(BadSite::Empty)
    );
    let note_only = NewMaskedEmail::for_site("", " Newsletter ").expect("a note is enough");
    assert_eq!(
        (
            note_only.for_domain.as_str(),
            note_only.description.as_str()
        ),
        ("", "Newsletter")
    );
    assert_eq!(note_only.state, MaskedState::Enabled);
}

#[tokio::test]
async fn a_new_address_without_a_site_sends_no_domain() {
    let fake = FakeJmap::start().await;
    fake.on(
        "MaskedEmail/set",
        |_| json!({ "created": { "new": { "id": "9", "email": "quiet.elk4321@fastmail.com" } } }),
    );
    let new = NewMaskedEmail::for_site("", "Newsletter").expect("note");
    let made = create(&offering(&fake), &new).await.expect("create");
    assert_eq!(made.site(), Some("Newsletter"));
    let sent = &fake.args("MaskedEmail/set")[0]["create"]["new"];
    assert!(sent.get("forDomain").is_none(), "{sent}");
}

#[test]
fn recipients_are_to_then_cc_addresses_in_order() {
    assert_eq!(
        recipients(
            "Shop <Thin.Pace@fastmail.com>, b@x.example",
            "\"C, D\" <c@x.example>"
        ),
        ["Thin.Pace@fastmail.com", "b@x.example", "c@x.example"]
    );
    assert!(recipients("", "").is_empty());
}

// -- Editing what an address is for (#250) --

#[tokio::test]
async fn an_edit_sends_the_site_and_note() {
    let fake = FakeJmap::start().await;
    fake.on("MaskedEmail/set", |_| json!({ "updated": { "1": null } }));
    let purpose = Purpose::typed("Shop.Example.com/sign-up", " Orders ").expect("purpose");
    edit(&offering(&fake), "1", &purpose).await.expect("edit");
    let args = &fake.args("MaskedEmail/set")[0];
    assert_eq!(args["accountId"], "me");
    assert_eq!(
        args["update"],
        json!({ "1": { "forDomain": "https://shop.example.com", "description": "Orders" } })
    );
}

#[tokio::test]
async fn an_edit_without_a_site_clears_it() {
    let fake = FakeJmap::start().await;
    fake.on("MaskedEmail/set", |_| json!({ "updated": { "1": null } }));
    let purpose = Purpose::typed("", "Newsletter").expect("a note is enough");
    edit(&offering(&fake), "1", &purpose).await.expect("edit");
    let change = &fake.args("MaskedEmail/set")[0]["update"]["1"];
    assert_eq!(change["forDomain"], "");
    assert_eq!(change["description"], "Newsletter");
}

#[tokio::test]
async fn a_refused_edit_is_its_set_error_and_nothing_without_the_capability() {
    let fake = FakeJmap::start().await;
    fake.on(
        "MaskedEmail/set",
        |_| json!({ "notUpdated": { "1": { "type": "invalidProperties" } } }),
    );
    let purpose = Purpose::typed("example.com", "").expect("site");
    let e = edit(&offering(&fake), "1", &purpose).await.unwrap_err();
    assert!(
        matches!(e, MaskedEmailError::Server(JmapError::SetFailed { .. })),
        "{e}"
    );
    let e = edit(&fake.client(), "1", &purpose).await.unwrap_err();
    assert!(matches!(e, MaskedEmailError::NotOffered), "{e}");
    assert_eq!(fake.args("MaskedEmail/set").len(), 1);
}

#[test]
fn an_edited_address_keeps_everything_but_its_purpose() {
    let before = MaskedEmail {
        for_domain: Some("https://old.example".into()),
        description: "Old".into(),
        state: MaskedState::Disabled,
        ..masked("1", "a@fastmail.com")
    };
    let after = before.with_purpose(&Purpose::typed("", "New").expect("note"));
    assert_eq!(
        after,
        MaskedEmail {
            for_domain: None,
            description: "New".into(),
            ..before
        }
    );
}

#[test]
fn the_site_to_edit_saves_back_unchanged() {
    for origin in [
        "https://shop.example.com",
        "http://intranet.example:8080",
        "https://bücher.example",
    ] {
        let address = MaskedEmail {
            for_domain: Some(origin.into()),
            ..masked("1", "a@fastmail.com")
        };
        let typed = address.typed_site();
        assert_eq!(
            Purpose::typed(&typed, "").map(|p| p.for_domain),
            Ok(Some(origin.to_owned())),
            "{typed}"
        );
    }
    assert_eq!(
        MaskedEmail {
            for_domain: Some("https://shop.example.com".into()),
            ..masked("1", "a@fastmail.com")
        }
        .typed_site(),
        "shop.example.com"
    );
    assert_eq!(masked("1", "a@fastmail.com").typed_site(), "");
}

#[test]
fn a_purpose_is_named_and_shown_as_its_address_would_be() {
    for (site, note) in [
        ("shop.example", "Orders"),
        ("", "Newsletter"),
        ("http://intranet.example", ""),
    ] {
        let purpose = Purpose::typed(site, note).expect("purpose");
        let address = masked("1", "a@fastmail.com").with_purpose(&purpose);
        assert_eq!(purpose.site(), address.site(), "{site} {note}");
        assert_eq!(purpose.typed_site(), address.typed_site(), "{site} {note}");
    }
}
