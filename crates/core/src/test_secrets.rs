//! Test doubles for credentials: a store in memory, and token endpoint
//! answers for `test_http`.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::engine::secrets::{Issued, IssuedTo, SecretStore};
use crate::test_http::Step;

/// Whether writes to the store work.
#[derive(Clone, Copy)]
pub(crate) enum Writes {
    Work,
    Fail,
}

/// `token` as a sign-in stores it, issued to `client` by `endpoint`.
pub(crate) fn issued_by(endpoint: &str, token: &str) -> String {
    let issued = Issued {
        token: token.into(),
        grant: IssuedTo {
            token_endpoint: endpoint.into(),
            client_id: "client".into(),
            resource: "https://mail.example.com".into(),
            scope: None,
        },
    };
    issued.secret().expect("a secret")
}

pub(crate) struct Memory {
    pub(crate) tokens: Mutex<HashMap<String, String>>,
    pub(crate) writes: Writes,
    pub(crate) reads_fail: bool,
    /// Where a renewal takes turns with other processes (`lock_dir`).
    pub(crate) lock_dir: Option<std::path::PathBuf>,
}

impl Memory {
    pub(crate) fn holding(account_id: &str, token: &str) -> Self {
        Self {
            tokens: Mutex::new(HashMap::from([(account_id.into(), token.into())])),
            writes: Writes::Work,
            reads_fail: false,
            lock_dir: None,
        }
    }

    /// Signed in, with a token `endpoint` issued.
    pub(crate) fn signed_in(account_id: &str, endpoint: &str, token: &str) -> Self {
        Self::holding(account_id, &issued_by(endpoint, token))
    }

    /// The stored token, without its grant.
    pub(crate) fn stored(&self, account_id: &str) -> Option<String> {
        let tokens = self.tokens.lock().unwrap();
        tokens
            .get(account_id)
            .map(|secret| Issued::token_in(secret))
    }
}

impl SecretStore for Memory {
    fn get(&self, account_id: &str) -> Result<Option<String>, String> {
        if self.reads_fail {
            return Err("keychain locked".into());
        }
        Ok(self.tokens.lock().unwrap().get(account_id).cloned())
    }
    fn set(&self, account_id: &str, token: &str) -> Result<(), String> {
        match self.writes {
            Writes::Work => {
                self.tokens
                    .lock()
                    .unwrap()
                    .insert(account_id.into(), token.into());
                Ok(())
            }
            Writes::Fail => Err("disk full".into()),
        }
    }
    fn discard(&self, account_id: &str) -> Result<(), String> {
        self.tokens.lock().unwrap().remove(account_id);
        Ok(())
    }
    fn lock_dir(&self) -> Option<std::path::PathBuf> {
        self.lock_dir.clone()
    }
}

pub(crate) fn answer(status: &str, body: &str) -> Vec<Step> {
    vec![Step::text(&format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    ))]
}

pub(crate) fn tokens(access: &str, refresh: &str) -> Vec<Step> {
    answer(
        "200 OK",
        &format!(
            r#"{{"access_token":"{access}","token_type":"Bearer","refresh_token":"{refresh}","expires_in":3600}}"#
        ),
    )
}
