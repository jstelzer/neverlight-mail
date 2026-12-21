//! Running the sorting rules on new mail (#339 step 3, `rules::sort_new`):
//! a message in the Inbox is moved and marked by the rule it matches, with
//! the handled keyword, in one change; run again, it's left alone.

use neverlight_mail_core::account_identity::ServerIdentity;
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::rules::{
    Action, Condition, Rule, RuleSet, Run, Scope, Sorted, Text, When, sort_new,
};
use neverlight_mail_test_support::{connect_client, test_cache};
use serde_json::{Value, json};

#[tokio::test]
async fn rules_sort_new_inbox_mail_once() {
    let (session, client) = connect_client().await;
    let identity = ServerIdentity::of(&session);
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let folder = created(
        &ask(
            &client,
            "Mailbox/set",
            json!({ "create": { "f": { "name": format!("Neverlight sort test {nonce}") } } }),
        )
        .await,
        "f",
    );
    let inbox = ask(
        &client,
        "Mailbox/query",
        json!({ "filter": { "role": "inbox" } }),
    )
    .await["ids"][0]
        .as_str()
        .expect("an inbox")
        .to_owned();
    let subject = format!("sort test {nonce}");
    let email = created(
        &ask(
            &client,
            "Email/set",
            json!({ "create": { "e": {
                "mailboxIds": { &inbox: true },
                "from": [{ "email": "sender@example.com" }],
                "subject": &subject,
                "textBody": [{ "partId": "t", "type": "text/plain" }],
                "bodyValues": { "t": { "value": "To be sorted.\n" } },
            }}}),
        )
        .await,
        "e",
    );

    let set = RuleSet {
        rules: vec![Rule {
            id: "r1".into(),
            name: "test".into(),
            scope: Scope::Account {
                username: identity.username.clone(),
                account_id: identity.account_id.clone(),
            },
            when: When::All,
            conditions: vec![Condition::Subject {
                text: Text::Contains(subject.clone()),
            }],
            actions: vec![
                Action::Move {
                    mailbox: folder.clone(),
                },
                Action::MarkRead,
            ],
        }],
        ..RuleSet::default()
    };
    let cache = test_cache();
    let run = Run {
        client: &client,
        cache: &cache,
        account_id: "test",
        identity: &identity,
        rules: &set,
    };
    let ids = [email.clone()];
    let first = sort_new(&run, &ids).await;
    let after = ask(
        &client,
        "Email/get",
        json!({ "ids": [&email], "properties": ["mailboxIds", "keywords"] }),
    )
    .await;
    let again = sort_new(&run, &ids).await;

    ask(&client, "Email/set", json!({ "destroy": [&email] })).await;
    ask(
        &client,
        "Mailbox/set",
        json!({ "destroy": [&folder], "onDestroyRemoveEmails": true }),
    )
    .await;

    let first = first.expect("sorted");
    assert_eq!(first.failed, vec![]);
    assert_eq!(first.done.len(), 1, "{first:?}");
    let got = &after["list"][0];
    assert_eq!(got["mailboxIds"], json!({ &folder: true }), "{got}");
    assert_eq!(got["keywords"]["$seen"], true, "{got}");
    assert_eq!(got["keywords"]["$neverlight-sorted"], true, "{got}");
    assert_eq!(again.expect("ran again"), Sorted::default());
}

/// One method's answer.
async fn ask(client: &JmapClient, method: &str, args: Value) -> Value {
    let resp = client
        .call(vec![client.method(method, args, "c")])
        .await
        .unwrap_or_else(|e| panic!("{method}: {e}"));
    let answer = &resp.method_responses[0];
    assert_ne!(answer.0, "error", "{method}: {}", answer.1);
    answer.1.clone()
}

fn created(answer: &Value, key: &str) -> String {
    answer["created"][key]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("not created: {answer}"))
        .to_string()
}
