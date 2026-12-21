//! Storing sorting rules in a message (#339). Step 1: what that needs from
//! a server: a folder of our own, left unsubscribed for other apps; a
//! message in it holding the rules as a JSON attachment, marked with a
//! keyword and a header of our own; each read back as written, and the
//! message found again by the keyword or the header (`docs/interop.md`). One
//! test per property, so a server that lacks one leaves out only that.
//! Then core's store on it (`rules::load` / `save`): a save read back, a
//! stale one refused, a newer format left alone.

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::rules::{
    Action, Condition, FORMAT, Found, Rule, RuleSet, SaveError, Scope, Text, When, load, save,
};
use neverlight_mail_test_support::connect_client;
use serde_json::{Value, json};

const KEYWORD: &str = "$neverlight-rules";
const HEADER: &str = "X-Neverlight-Rules";

/// Unicode, escapes, a trailing space and both line ends: what a server
/// rewriting a part (charset, line ends, trailing white space) would change.
const RULES: &[u8] = b"{\"version\":1,\"rules\":[{\"id\":\"r1\",\"from\":\"\xc3\xbcber@example.com\",\"note\":\"a \\\"quoted\\\" \xe2\x86\x92 move\"}]} \n\r\n";

#[tokio::test]
async fn rules_folder_can_be_left_unsubscribed() {
    let stored = Stored::new().await;
    let outcome = async {
        let got = ask(
            &stored.client,
            "Mailbox/get",
            json!({ "ids": [&stored.folder], "properties": ["isSubscribed"] }),
        )
        .await?;
        same(&got["list"][0]["isSubscribed"], &json!(false))
    }
    .await;
    stored.finish(outcome).await;
}

#[tokio::test]
async fn rules_keyword_is_kept_and_found() {
    let stored = Stored::new().await;
    let outcome = async {
        let got = ask(
            &stored.client,
            "Email/get",
            json!({ "ids": [&stored.email], "properties": ["keywords"] }),
        )
        .await?;
        same(&got["list"][0]["keywords"][KEYWORD], &json!(true))?;
        let found = ask(
            &stored.client,
            "Email/query",
            json!({ "filter": { "hasKeyword": KEYWORD } }),
        )
        .await?;
        listed(&found, &stored.email)
    }
    .await;
    stored.finish(outcome).await;
}

#[tokio::test]
async fn rules_keyword_finds_only_its_messages() {
    let stored = Stored::new().await;
    let outcome = async {
        let found = ask(
            &stored.client,
            "Email/query",
            json!({ "filter": { "hasKeyword": KEYWORD } }),
        )
        .await?;
        same(&found["ids"], &json!([&stored.email]))
    }
    .await;
    stored.finish(outcome).await;
}

#[tokio::test]
async fn rules_attachment_comes_back_byte_for_byte() {
    let stored = Stored::new().await;
    let outcome = async {
        let got = ask(
            &stored.client,
            "Email/get",
            json!({ "ids": [&stored.email], "properties": ["attachments"] }),
        )
        .await?;
        let attachments = &got["list"][0]["attachments"];
        let part = attachments
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["name"] == json!("rules.json"))
            .ok_or_else(|| format!("no rules.json attachment: {attachments}"))?;
        same(&part["type"], &json!("application/json"))?;
        let blob = part["blobId"].as_str().ok_or("no blobId")?;
        let bytes = stored
            .client
            .download_blob(blob)
            .await
            .map_err(|e| e.to_string())?;
        if bytes != RULES {
            return Err(format!("changed: {:?}", String::from_utf8_lossy(&bytes)));
        }
        Ok(())
    }
    .await;
    stored.finish(outcome).await;
}

#[tokio::test]
async fn rules_header_is_kept() {
    let stored = Stored::new().await;
    let outcome = async {
        let property = format!("header:{HEADER}:asText");
        let got = ask(
            &stored.client,
            "Email/get",
            json!({ "ids": [&stored.email], "properties": [&property] }),
        )
        .await?;
        let value = &got["list"][0][&property];
        match value.as_str().map(str::trim) {
            Some("1") => Ok(()),
            _ => Err(format!("the header: {value}")),
        }
    }
    .await;
    stored.finish(outcome).await;
}

#[tokio::test]
async fn rules_header_is_found() {
    let stored = Stored::new().await;
    let outcome = async {
        // A server may index a new message after answering: a minute's
        // grace, so "not found" means not found.
        let mut last = Err(String::new());
        for _ in 0..30 {
            let found = ask(
                &stored.client,
                "Email/query",
                json!({ "filter": { "header": [HEADER] } }),
            )
            .await?;
            last = listed(&found, &stored.email);
            if last.is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
        last
    }
    .await;
    stored.finish(outcome).await;
}

#[tokio::test]
async fn rules_saved_are_loaded_back() {
    let client = clean_client().await;
    let outcome = async {
        let Found::Nothing(first) = load(&client).await.map_err(|e| e.to_string())? else {
            return Err("found rules before saving any".into());
        };
        let saved = save(&client, &first, &rules("first"))
            .await
            .map_err(|e| e.to_string())?;
        match load(&client).await.map_err(|e| e.to_string())? {
            Found::Rules { set, version } if set == rules("first") && version == saved => {}
            other => return Err(format!("loaded {other:?}")),
        }
        let folder = ask(
            &client,
            "Mailbox/get",
            json!({ "properties": ["name", "isSubscribed"] }),
        )
        .await?;
        let ours = folder["list"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|m| m["name"] == "Neverlight")
            .ok_or("no Neverlight folder")?;
        same(&ours["isSubscribed"], &json!(false))?;

        let again = save(&client, &saved, &rules("second"))
            .await
            .map_err(|e| e.to_string())?;
        match load(&client).await.map_err(|e| e.to_string())? {
            Found::Rules { set, version } if set == rules("second") && version == again => {}
            other => return Err(format!("loaded {other:?}")),
        }
        let left = marked(&client).await?;
        same(&json!(left.len()), &json!(1))
    }
    .await;
    finish_clean(&client, outcome).await;
}

#[tokio::test]
async fn rules_saved_from_a_stale_load_are_refused() {
    let client = clean_client().await;
    let outcome = async {
        let Found::Nothing(stale) = load(&client).await.map_err(|e| e.to_string())? else {
            return Err("found rules before saving any".into());
        };
        save(&client, &stale, &rules("theirs"))
            .await
            .map_err(|e| e.to_string())?;
        match save(&client, &stale, &rules("mine")).await {
            Err(SaveError::Changed) => {}
            other => return Err(format!("the stale save: {other:?}")),
        }
        match load(&client).await.map_err(|e| e.to_string())? {
            Found::Rules { set, .. } if set == rules("theirs") => Ok(()),
            other => Err(format!("loaded {other:?}")),
        }
    }
    .await;
    finish_clean(&client, outcome).await;
}

#[tokio::test]
async fn rules_from_a_newer_format_are_left_alone() {
    let client = clean_client().await;
    let outcome = async {
        let newer = format!("{{\"format\":{},\"rules\":[]}}", FORMAT + 1);
        let stored = Stored::create(&client, newer.as_bytes()).await;
        match load(&client).await.map_err(|e| e.to_string())? {
            Found::Newer { format } if format == FORMAT + 1 => {}
            other => return Err(format!("loaded {other:?}")),
        }
        ask(
            &client,
            "Mailbox/set",
            json!({ "destroy": [&stored.folder], "onDestroyRemoveEmails": true }),
        )
        .await
        .map(drop)
    }
    .await;
    finish_clean(&client, outcome).await;
}

/// A one-rule set told apart by its name.
fn rules(name: &str) -> RuleSet {
    RuleSet {
        format: FORMAT,
        rules: vec![Rule {
            id: "r1".into(),
            name: name.into(),
            scope: Scope::AllAccounts,
            when: When::All,
            conditions: vec![Condition::Subject {
                text: Text::Contains("[neverlight rules test]".into()),
            }],
            actions: vec![Action::MarkRead],
        }],
    }
}

/// A client on an account with no rules messages: what an earlier failed
/// run left is removed first. The Neverlight folder stays: Cyrus refuses to
/// destroy a folder named as one it destroyed a moment before ("Mailbox
/// already exists"), and a save uses the one there.
async fn clean_client() -> JmapClient {
    let (_session, client) = connect_client().await;
    clean(&client).await.expect("clean the account");
    client
}

/// Remove the rules messages, then fail if the test did.
async fn finish_clean(client: &JmapClient, outcome: Result<(), String>) {
    clean(client).await.expect("clean the account");
    if let Err(why) = outcome {
        panic!("{why}");
    }
}

async fn clean(client: &JmapClient) -> Result<(), String> {
    let ids = marked(client).await?;
    if !ids.is_empty() {
        let done = ask(client, "Email/set", json!({ "destroy": ids })).await?;
        same(&done["notDestroyed"], &Value::Null)?;
    }
    Ok(())
}

/// The messages with the keyword, checked one by one: James's search also
/// finds messages without it.
async fn marked(client: &JmapClient) -> Result<Vec<String>, String> {
    let found = ask(
        client,
        "Email/query",
        json!({ "filter": { "hasKeyword": KEYWORD } }),
    )
    .await?;
    let got = ask(
        client,
        "Email/get",
        json!({ "ids": found["ids"], "properties": ["keywords"] }),
    )
    .await?;
    Ok(got["list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["keywords"][KEYWORD] == true)
        .filter_map(|e| e["id"].as_str().map(str::to_owned))
        .collect())
}

/// A rules message in a folder of its own, removed by `finish`.
struct Stored {
    client: JmapClient,
    folder: String,
    email: String,
}

impl Stored {
    async fn new() -> Self {
        let (_session, client) = connect_client().await;
        Self::create(&client, RULES).await
    }

    /// One holding `rules`, made with `client`.
    async fn create(client: &JmapClient, rules: &[u8]) -> Self {
        let client = client.clone();
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let made = ask(
            &client,
            "Mailbox/set",
            json!({ "create": { "f": {
                "name": format!("Neverlight test {nonce}"),
                "isSubscribed": false,
            }}}),
        )
        .await
        .expect("Mailbox/set");
        let folder = created(&made, "f");
        let blob = client
            .upload_blob(rules, "application/json")
            .await
            .expect("upload the rules");
        let made = ask(
            &client,
            "Email/set",
            json!({ "create": { "r": {
                "mailboxIds": { &folder: true },
                "keywords": { "$seen": true, KEYWORD: true },
                "from": [{ "email": "rules@neverlight.invalid" }],
                "subject": format!("Neverlight Mail sorting rules {nonce}"),
                format!("header:{HEADER}:asText"): "1",
                // As drafts attach files (drafts/sync.rs): James drops a
                // part given in `bodyStructure`.
                "textBody": [{ "partId": "t", "type": "text/plain" }],
                "attachments": [{
                    "blobId": blob,
                    "type": "application/json",
                    "name": "rules.json",
                    "disposition": "attachment",
                }],
                "bodyValues": { "t": { "value": "Neverlight Mail keeps its sorting rules here.\n" } },
            }}}),
        )
        .await
        .expect("Email/set");
        let email = created(&made, "r");
        Self {
            client,
            folder,
            email,
        }
    }

    /// Remove the folder and its mail, then fail if the test did.
    async fn finish(self, outcome: Result<(), String>) {
        let done = ask(
            &self.client,
            "Mailbox/set",
            json!({ "destroy": [&self.folder], "onDestroyRemoveEmails": true }),
        )
        .await
        .expect("destroy the folder");
        assert!(done["notDestroyed"].is_null(), "{done}");
        if let Err(why) = outcome {
            panic!("{why}");
        }
    }
}

/// One method's answer; a method error is the server's text.
async fn ask(client: &JmapClient, method: &str, args: Value) -> Result<Value, String> {
    let resp = client
        .call(vec![client.method(method, args, "c")])
        .await
        .map_err(|e| format!("{method}: {e}"))?;
    let answer = &resp.method_responses[0];
    if answer.0 == "error" {
        return Err(format!("{method}: {}", answer.1));
    }
    Ok(answer.1.clone())
}

fn created(answer: &Value, key: &str) -> String {
    answer["created"][key]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("not created: {answer}"))
        .to_string()
}

fn same(got: &Value, want: &Value) -> Result<(), String> {
    match got == want {
        true => Ok(()),
        false => Err(format!("got {got}, want {want}")),
    }
}

fn listed(query: &Value, id: &str) -> Result<(), String> {
    match query["ids"]
        .as_array()
        .is_some_and(|ids| ids.iter().any(|i| i == id))
    {
        true => Ok(()),
        false => Err(format!("{id} not found: {query}")),
    }
}
