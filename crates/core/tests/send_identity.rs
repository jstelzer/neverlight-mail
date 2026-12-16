//! Integration tests: identity discovery. Sending is in `drafts_sync.rs`.

use neverlight_mail_core::submit;
use neverlight_mail_test_support::connect_client;

#[tokio::test]
async fn fetches_identities() {
    let (_session, client) = connect_client().await;

    let identities = submit::get_identities(&client)
        .await
        .expect("get_identities failed");

    assert!(!identities.is_empty(), "should have at least one identity");

    eprintln!("Identities ({}):", identities.len());
    for id in &identities {
        eprintln!("  {} — {} <{}>", id.id, id.name, id.email);
    }
}

/// The vacation response (#178): turned on with a window, subject and
/// text, read back as saved, then put back as it was.
#[tokio::test]
async fn the_vacation_response_is_saved_and_read_back() {
    use neverlight_mail_core::vacation::{self, AutoReply, VacationResponse};

    let (_session, client) = connect_client().await;
    let before = vacation::get(&client)
        .await
        .expect("get")
        .expect("the server offers no vacation response");

    let from: jiff::Timestamp = "2030-07-01T08:00:00Z".parse().unwrap();
    let away = VacationResponse {
        reply: AutoReply::On,
        from: Some(from),
        until: Some(from + jiff::SignedDuration::from_hours(24 * 14)),
        subject: Some("[neverlight test] Away".into()),
        text: "Back in two weeks.\n".into(),
    };
    vacation::set(&client, &away).await.expect("set");
    let read = vacation::get(&client).await.expect("get").expect("offered");
    vacation::set(&client, &before).await.expect("put back");

    assert_eq!(read, away);
}

/// Masked Email (#177, Fastmail only): the test's own address (made once,
/// then reused, so runs don't pile up deleted ones) is disabled, then
/// enabled again; its note is edited, then its site cleared (#250), then
/// both put back. Each change reads back.
#[tokio::test]
async fn a_masked_address_is_changed_and_read_back() {
    use neverlight_mail_core::masked_email::{
        self, MaskedEmail, MaskedState, NewMaskedEmail, Purpose,
    };

    const SITE: &str = "https://test.neverlight.com";
    let (_session, client) = connect_client().await;
    let read = |id: String| {
        let client = &client;
        async move {
            let all = masked_email::list(client)
                .await
                .expect("list")
                .expect("offered");
            all.into_iter().find(|m| m.id == id).expect("listed")
        }
    };
    let state_of = |id: String| async { read(id).await.state };
    let purpose_of = |id: String| async {
        let m: MaskedEmail = read(id).await;
        (m.for_domain, m.description)
    };

    let all = masked_email::list(&client)
        .await
        .expect("list")
        .expect("the server offers no Masked Email");
    let reusable = all
        .into_iter()
        .find(|m| m.for_domain.as_deref() == Some(SITE) && m.state != MaskedState::Deleted);
    let ours = match reusable {
        Some(m) => m,
        None => masked_email::create(
            &client,
            &NewMaskedEmail {
                for_domain: SITE.into(),
                description: "[neverlight test]".into(),
                state: MaskedState::Enabled,
            },
        )
        .await
        .expect("create"),
    };

    masked_email::set_state(&client, &ours.id, MaskedState::Disabled)
        .await
        .expect("disable");
    assert_eq!(state_of(ours.id.clone()).await, MaskedState::Disabled);
    masked_email::set_state(&client, &ours.id, MaskedState::Enabled)
        .await
        .expect("enable");
    assert_eq!(state_of(ours.id.clone()).await, MaskedState::Enabled);

    let edit = |site: &str, note: &str| {
        let (client, id) = (&client, ours.id.clone());
        let purpose = Purpose::typed(site, note).expect("purpose");
        async move {
            masked_email::edit(client, &id, &purpose)
                .await
                .expect("edit")
        }
    };
    edit(SITE, "[neverlight test] edited").await;
    assert_eq!(
        purpose_of(ours.id.clone()).await,
        (Some(SITE.to_owned()), "[neverlight test] edited".to_owned())
    );
    edit("", "[neverlight test] no site").await;
    assert_eq!(
        purpose_of(ours.id.clone()).await,
        (None, "[neverlight test] no site".to_owned())
    );
    // As it was, so the next run finds it.
    edit(SITE, "[neverlight test]").await;
    assert_eq!(
        purpose_of(ours.id.clone()).await,
        (Some(SITE.to_owned()), "[neverlight test]".to_owned())
    );
}

/// Contacts (#179): two cards made in the account's default address book
/// are found by name and address after a sync; a change and a removal come
/// through the next one (`ContactCard/changes`). The cards are removed at
/// the end. Each run's cards carry their own word, so a server holding an
/// earlier run's doesn't match.
#[tokio::test]
async fn contacts_are_synced_and_suggested() {
    use neverlight_mail_core::contacts::{self, ContactsSync};
    use neverlight_mail_test_support::test_cache;
    use serde_json::{Value, json};

    const CAP: &str = "urn:ietf:params:jmap:contacts";
    let (_session, client) = connect_client().await;
    let call = |name: &str, args: Value| {
        let client = &client;
        let method = client.method(name, args, "c");
        async move {
            let resp = client.call_with(&[CAP], vec![method]).await.expect("call");
            resp.method_responses.into_iter().next().expect("answer").1
        }
    };
    let books = call("AddressBook/get", json!({})).await;
    let books = books["list"].as_array().expect("address books");
    let book = books
        .iter()
        .find(|b| b["isDefault"] == json!(true))
        .or(books.first())
        .and_then(|b| b["id"].as_str())
        .expect("an address book")
        .to_owned();
    let word = format!(
        "nltest{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time")
            .as_millis()
    );
    let new_card = |given: &str, email: String| {
        json!({
            "@type": "Card",
            "version": "1.0",
            "kind": "individual",
            "addressBookIds": { &book: true },
            "name": { "components": [
                { "kind": "given", "value": given },
                { "kind": "surname", "value": word },
            ]},
            "emails": { "e1": { "address": email } },
        })
    };
    let made = call(
        "ContactCard/set",
        json!({ "create": {
            "ada": new_card("Ada", format!("ada.{word}@example.com")),
            "grace": new_card("Grace", format!("grace.{word}@example.com")),
        }}),
    )
    .await;
    let id = |key: &str| {
        made["created"][key]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("{key} not created: {made}"))
            .to_owned()
    };
    let (ada, grace) = (id("ada"), id("grace"));

    let cache = test_cache();
    let synced = contacts::sync(&client, &cache, "test").await.expect("sync");
    assert!(matches!(synced, ContactsSync::Synced { .. }), "{synced:?}");
    let suggest = |typed: String| {
        let cache = cache.clone();
        async move {
            let mut found: Vec<String> = cache
                .suggest_contacts("test".into(), typed, 10)
                .await
                .expect("suggest")
                .iter()
                .map(|c| c.recipient())
                .collect();
            found.sort();
            found
        }
    };
    assert_eq!(
        suggest(word.clone()).await,
        [
            format!("Ada {word} <ada.{word}@example.com>"),
            format!("Grace {word} <grace.{word}@example.com>"),
        ]
    );
    assert_eq!(
        suggest(format!("grace.{word}")).await,
        [format!("Grace {word} <grace.{word}@example.com>")]
    );

    let changed = call(
        "ContactCard/set",
        json!({
            "update": { &ada: { "emails": { "e1": { "address": format!("countess.{word}@example.com") } } } },
            "destroy": [&grace],
        }),
    )
    .await;
    assert!(changed["notUpdated"].is_null(), "{changed}");
    contacts::sync(&client, &cache, "test")
        .await
        .expect("changes");
    assert_eq!(
        suggest(word.clone()).await,
        [format!("Ada {word} <countess.{word}@example.com>")]
    );

    let gone = call("ContactCard/set", json!({ "destroy": [&ada] })).await;
    assert!(gone["notDestroyed"].is_null(), "{gone}");
    contacts::sync(&client, &cache, "test")
        .await
        .expect("removal");
    assert!(suggest(word).await.is_empty());
}
