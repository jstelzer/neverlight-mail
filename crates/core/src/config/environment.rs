//! The account the environment variables describe: no entry in the config
//! file, so its id says which login it is, and whose mailbox that opened is
//! kept beside the config (`environment.json`). Another login gets another
//! id, so its mail, drafts and outbox never mix with this one's in the cache.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};

use super::account::AccountId;
use super::file::{atomic_write, lock_config};
use crate::engine::account_identity::{OtherMailbox, ServerIdentity};
use crate::engine::error::ConnectError;

const FILE: &str = "environment.json";
const PREFIX: &str = "env-";

/// The id for a login: the same on every start.
pub(crate) fn account_id(jmap_url: &str, username: &str) -> AccountId {
    let login = format!("{}\0{}", jmap_url.trim(), username.trim().to_lowercase());
    let hash: String = Sha256::digest(login.as_bytes())[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("{PREFIX}{hash}")
}

/// Whether `account_id` is an environment login's (others are UUIDs).
pub(crate) fn is_environment(account_id: &str) -> bool {
    account_id.starts_with(PREFIX)
}

/// Record whose mailbox the login opens, and refuse another one later.
pub(crate) fn settle(
    dir: &Path,
    account_id: &str,
    identity: &ServerIdentity,
) -> Result<(), ConnectError> {
    let _one_at_a_time = lock_config(dir).map_err(ConnectError::Unchecked)?;
    let path = dir.join(FILE);
    let unread = |e: String| ConnectError::Unchecked(format!("read {FILE}: {e}"));
    let mut known: BTreeMap<AccountId, ServerIdentity> = match path.exists() {
        true => {
            let text = fs::read_to_string(&path).map_err(|e| unread(e.to_string()))?;
            serde_json::from_str(&text).map_err(|e| unread(e.to_string()))?
        }
        false => BTreeMap::new(),
    };
    if let Some(before) = known.get(account_id) {
        if before.account_id == identity.account_id {
            return Ok(());
        }
        return Err(OtherMailbox {
            opened: identity.username.clone(),
            expected: before.username.clone(),
        }
        .into());
    }
    known.insert(account_id.to_owned(), identity.clone());
    let json =
        serde_json::to_string_pretty(&known).map_err(|e| ConnectError::Unchecked(e.to_string()))?;
    atomic_write(&path, json.as_bytes())
        .map_err(|e| ConnectError::Unchecked(format!("save {FILE}: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://mail.example/jmap/session";

    fn identity(username: &str, account_id: &str) -> ServerIdentity {
        ServerIdentity {
            username: username.into(),
            account_id: account_id.into(),
        }
    }

    #[test]
    fn each_login_has_its_own_id() {
        let alice = account_id(URL, "alice");
        assert_eq!(alice, account_id(URL, " Alice "));
        assert_ne!(alice, account_id(URL, "bob"));
        assert_ne!(alice, account_id("https://other.example/jmap", "alice"));
        assert!(is_environment(&alice));
        assert!(!is_environment(&super::super::new_account_id()));
    }

    /// The same username, with a token that opens someone else's mailbox.
    #[test]
    fn a_login_that_opens_another_mailbox_is_refused() {
        let dir = std::env::temp_dir().join(format!("nlm-env-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let id = account_id(URL, "alice");
        settle(&dir, &id, &identity("alice", "u1")).expect("first");
        settle(&dir, &id, &identity("alice", "u1")).expect("again");
        let refused = settle(&dir, &id, &identity("bob", "u2")).unwrap_err();
        assert!(matches!(refused, ConnectError::OtherMailbox(_)));

        fs::write(dir.join(FILE), "garbled").expect("write");
        let unread = settle(&dir, &id, &identity("alice", "u1")).unwrap_err();
        assert!(matches!(unread, ConnectError::Unchecked(_)));
        let _ = fs::remove_dir_all(&dir);
    }
}
