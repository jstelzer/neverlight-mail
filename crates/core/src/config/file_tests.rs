use super::*;

#[test]
fn remove_takes_only_the_named_account() {
    let account = |id: &str| FileAccountConfig {
        id: id.into(),
        label: id.into(),
        jmap_url: "https://mail.example/jmap/session".into(),
        username: id.into(),
        auth: AuthBackend::Keyring,
        email_addresses: Vec::new(),
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
        server_identity: None,
    };
    let mut multi = MultiAccountFileConfig {
        accounts: vec![account("a"), account("b"), account("c")],
    };
    assert_eq!(multi.remove("b").map(|a| a.id), Some("b".to_string()));
    assert!(multi.remove("b").is_none());
    let left: Vec<_> = multi.accounts.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(left, ["a", "c"]);
}

#[test]
fn auth_backend_keyring_roundtrips() {
    let backend = AuthBackend::Keyring;
    let json = serde_json::to_string(&backend).unwrap();
    assert!(json.contains(r#""backend":"keyring""#));
    let parsed: AuthBackend = serde_json::from_str(&json).unwrap();
    assert!(matches!(parsed, AuthBackend::Keyring));
}

#[test]
fn auth_backend_plaintext_roundtrips() {
    let backend = AuthBackend::Plaintext {
        value: "fmu1-secret".into(),
    };
    let json = serde_json::to_string(&backend).unwrap();
    let parsed: AuthBackend = serde_json::from_str(&json).unwrap();
    match parsed {
        AuthBackend::Plaintext { value } => assert_eq!(value, "fmu1-secret"),
        _ => panic!("expected Plaintext"),
    }
}

/// #176: the granted scope is kept; a file from before it was kept reads
/// as `None`.
#[test]
fn an_oauth_backend_keeps_its_scope_and_older_files_have_none() {
    let backend = AuthBackend::OAuth {
        issuer: "https://auth.fastmail.com".into(),
        client_id: "c".into(),
        resource: "https://api.fastmail.com/jmap/session".into(),
        token_endpoint: "https://auth.fastmail.com/token".into(),
        scope: Some("urn:ietf:params:oauth:scope:mail".into()),
        refresh_token_plaintext: None,
        tokens_carry_grant: false,
    };
    let json = serde_json::to_string(&backend).unwrap();
    let AuthBackend::OAuth { scope, .. } = serde_json::from_str(&json).unwrap() else {
        panic!("expected OAuth");
    };
    assert_eq!(scope.as_deref(), Some("urn:ietf:params:oauth:scope:mail"));

    let older =
        r#"{"backend":"oauth","issuer":"i","client_id":"c","resource":"r","token_endpoint":"t"}"#;
    let AuthBackend::OAuth { scope, .. } = serde_json::from_str(older).unwrap() else {
        panic!("expected OAuth");
    };
    assert_eq!(scope, None);
}

#[test]
fn auth_backend_oauth_roundtrips() {
    let backend = AuthBackend::OAuth {
        issuer: "https://auth.fastmail.com".into(),
        client_id: "client-123".into(),
        resource: "https://api.fastmail.com/jmap/session".into(),
        token_endpoint: "https://auth.fastmail.com/token".into(),
        scope: None,
        refresh_token_plaintext: None,
        tokens_carry_grant: false,
    };
    let json = serde_json::to_string(&backend).unwrap();
    assert!(json.contains(r#""backend":"oauth""#));
    let parsed: AuthBackend = serde_json::from_str(&json).unwrap();
    match parsed {
        AuthBackend::OAuth {
            issuer, client_id, ..
        } => {
            assert_eq!(issuer, "https://auth.fastmail.com");
            assert_eq!(client_id, "client-123");
        }
        _ => panic!("expected OAuth"),
    }
}

#[test]
fn legacy_keyring_config_deserializes() {
    // Existing config files use "auth_token" field name — test that alias works
    let json = r#"{
        "id": "test-id",
        "label": "Test",
        "jmap_url": "https://api.fastmail.com/jmap/session",
        "username": "test@fastmail.com",
        "auth_token": {"backend": "keyring"},
        "email_addresses": ["test@fastmail.com"]
    }"#;
    let fac: FileAccountConfig = serde_json::from_str(json).unwrap();
    assert!(matches!(fac.auth, AuthBackend::Keyring));
}

#[test]
fn new_auth_field_deserializes() {
    let json = r#"{
        "id": "test-id",
        "label": "Test",
        "jmap_url": "https://api.fastmail.com/jmap/session",
        "username": "test@fastmail.com",
        "auth": {"backend": "oauth", "issuer": "https://auth.example.com", "client_id": "c1", "resource": "https://api.example.com", "token_endpoint": "https://auth.example.com/token"},
        "email_addresses": ["test@fastmail.com"]
    }"#;
    let fac: FileAccountConfig = serde_json::from_str(json).unwrap();
    assert!(matches!(fac.auth, AuthBackend::OAuth { .. }));
}

#[test]
fn config_round_trips_history_sync() {
    let account = |extra: &str| {
        format!(
            r#"{{
                "id": "test-id",
                "label": "Test",
                "jmap_url": "https://api.fastmail.com/jmap/session",
                "username": "test@fastmail.com",
                "auth": {{"backend": "keyring"}},
                "email_addresses": []{extra}
            }}"#
        )
    };
    let parse = |json: &str| serde_json::from_str::<FileAccountConfig>(json).unwrap();

    let capped = parse(&account(
        r#", "history_sync": {"mode": "on", "max_per_mailbox": 5000}"#,
    ));
    assert_eq!(
        capped.history_sync,
        HistorySync::On {
            max_per_mailbox: Some(5000)
        }
    );
    let reparsed = parse(&serde_json::to_string(&capped).unwrap());
    assert_eq!(reparsed.history_sync, capped.history_sync);

    let all = parse(&account(r#", "history_sync": {"mode": "on"}"#));
    assert_eq!(
        all.history_sync,
        HistorySync::On {
            max_per_mailbox: None
        }
    );

    // Absent means off, and off is left out when saved.
    let off = parse(&account(""));
    assert_eq!(off.history_sync, HistorySync::Off);
    assert!(
        !serde_json::to_string(&off)
            .unwrap()
            .contains("history_sync")
    );
}

#[cfg(unix)]
mod permissions {
    use super::super::atomic_write;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    /// A fresh directory under the temp dir; `config` inside it doesn't exist yet.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nm-config-{name}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).expect("metadata").permissions().mode() & 0o777
    }

    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
    }

    #[test]
    fn a_new_config_and_its_directory_are_owner_only() {
        let root = scratch("new");
        let path = root.join("config").join("config.json");
        atomic_write(&path, b"{}").expect("write");
        assert_eq!(fs::read(&path).expect("read"), b"{}");
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().expect("parent")), 0o700);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn saving_tightens_a_readable_config_and_directory() {
        let root = scratch("existing");
        let dir = root.join("config");
        fs::create_dir(&dir).expect("dir");
        let path = dir.join("config.json");
        fs::write(&path, b"old").expect("old config");
        set_mode(&dir, 0o755);
        set_mode(&path, 0o644);

        atomic_write(&path, b"new").expect("write");
        assert_eq!(fs::read(&path).expect("read"), b"new");
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(&dir), 0o700);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_leftover_temp_file_doesnt_pass_on_its_mode() {
        let root = scratch("leftover");
        let path = root.join("config.json");
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, b"partial").expect("leftover temp");
        set_mode(&tmp, 0o666);

        atomic_write(&path, b"{}").expect("write");
        assert_eq!(fs::read(&path).expect("read"), b"{}");
        assert_eq!(mode(&path), 0o600);
        assert!(!tmp.exists(), "temp file left behind");
        let _ = fs::remove_dir_all(&root);
    }
}
