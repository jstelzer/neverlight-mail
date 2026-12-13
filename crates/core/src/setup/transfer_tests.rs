use super::*;

const URL: &str = "https://mail.example/jmap/session";

fn grant() -> OAuthGrant {
    OAuthGrant {
        issuer: "https://auth.example".into(),
        client_id: "client-for-the-host".into(),
        resource: "https://mail.example".into(),
        token_endpoint: "https://auth.example/token".into(),
        access_token: "access-token-stays-on-the-desktop".into(),
        refresh_token: "refresh-token-in-transit".into(),
        scope: "urn:ietf:params:oauth:scope:mail".into(),
    }
}

#[test]
fn a_grant_sealed_for_a_key_opens_with_it_without_the_access_token() {
    let host = GrantReceiver::new();
    let blob = seal_grant(URL, &grant(), &host.key()).unwrap();

    assert!(blob.starts_with("-----BEGIN AGE ENCRYPTED FILE-----"));
    for secret in [
        "refresh-token-in-transit",
        "access-token-stays-on-the-desktop",
    ] {
        assert!(!blob.contains(secret), "{secret} in clear");
    }
    let received = host.open(&blob).unwrap();
    assert_eq!(received.jmap_url(), URL);
    assert_eq!(received.0.refresh_token, "refresh-token-in-transit");
    assert_eq!(received.0.client_id, "client-for-the-host");
    assert_eq!(received.0.scope, "urn:ietf:params:oauth:scope:mail", "#176");
    let json = serde_json::to_string(&received.0).unwrap();
    assert!(
        !json.contains("access-token"),
        "the access token stays behind"
    );
}

/// A blob made for another import (or a second one for an earlier key)
/// doesn't open, and says why.
#[test]
fn a_grant_for_another_key_does_not_open() {
    let blob = seal_grant(URL, &grant(), &GrantReceiver::new().key()).unwrap();
    let opened = GrantReceiver::new().open(&blob);
    assert!(matches!(opened, Err(TransferError::NotForThisKey(_))));
}

#[test]
fn a_damaged_grant_does_not_open() {
    let host = GrantReceiver::new();
    let blob = seal_grant(URL, &grant(), &host.key()).unwrap();
    let mut lines: Vec<String> = blob.lines().map(String::from).collect();
    // One base64 character of the body, always changed (a replacement
    // that could equal the original made this pass now and then).
    let middle = lines.len() / 2;
    let first = lines[middle].remove(0);
    lines[middle].insert(0, if first == 'A' { 'B' } else { 'A' });
    assert!(host.open(&lines.join("\n")).is_err());
    let cut: String = blob.lines().take(3).collect::<Vec<_>>().join("\n");
    assert!(GrantReceiver::new().open(&cut).is_err());
}

#[test]
fn both_sides_show_the_same_fingerprint_and_other_keys_differ() {
    let host = GrantReceiver::new();
    let shown = host.fingerprint();
    assert_eq!(key_fingerprint(&host.key()).unwrap(), shown);
    assert_eq!(
        key_fingerprint(&format!("  {}\n", host.key())).unwrap(),
        shown,
        "pasted"
    );
    assert_ne!(GrantReceiver::new().fingerprint(), shown);
    assert_eq!(shown.len(), 24, "five groups of four: {shown}");
    assert_eq!(shown.matches('-').count(), 4);
}

#[test]
fn something_else_pasted_as_the_key_is_refused() {
    for bad in ["", "age1notakey", "ssh-ed25519 AAAA"] {
        assert!(
            matches!(key_fingerprint(bad), Err(TransferError::BadKey(_))),
            "{bad:?}"
        );
        assert!(matches!(
            seal_grant(URL, &grant(), bad),
            Err(TransferError::BadKey(_))
        ));
    }
}

#[test]
fn an_unknown_format_is_refused() {
    let host = GrantReceiver::new();
    let recipient = host.key.to_public();
    let later = serde_json::json!({"version": 2, "jmap_url": URL});
    let encryptor =
        age::Encryptor::with_recipients(iter::once(&recipient as &dyn age::Recipient)).unwrap();
    let mut out = vec![];
    let armor =
        age::armor::ArmoredWriter::wrap_output(&mut out, age::armor::Format::AsciiArmor).unwrap();
    let mut w = encryptor.wrap_output(armor).unwrap();
    w.write_all(later.to_string().as_bytes()).unwrap();
    w.finish().unwrap().finish().unwrap();
    // A later format may not parse as this one at all; either way, refused.
    let opened = host.open(std::str::from_utf8(&out).unwrap());
    assert!(
        matches!(
            opened,
            Err(TransferError::Version(2) | TransferError::Failed(_))
        ),
        "{:?}",
        opened.err()
    );
}

/// #176: a grant sealed by a desktop that predates the scope opens, with
/// none (its renewal asks for mail only).
#[test]
fn a_grant_without_a_scope_opens() {
    let older = r#"{"version":1,"jmap_url":"u","issuer":"i","client_id":"c","resource":"r","token_endpoint":"t","refresh_token":"rt"}"#;
    let sealed: Sealed = serde_json::from_str(older).unwrap();
    assert_eq!(sealed.scope, "");
}
