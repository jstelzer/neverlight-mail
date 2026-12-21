//! Trusted senders (#215, core `trust`): a sender's address set to always
//! show its messages as their original, with remote content blocked or
//! loaded. The list is COSMIC's own, per account (`cosmic.json`, core
//! `ClientPrefs.trusted_senders`).
//!
//! A loaded card from a trusted sender asks for its original
//! (`request_inline`): core's `email::get_original`, then core's `decide`
//! on it (a DMARC pass from the account's own mail server), then the HTML
//! view helper's snapshot, shown in the card in place of the text, its
//! links under it. Otherwise the text shows, and the card says why. Each
//! load carries a token and an abort handle: replacing or dropping a card's
//! state (another load, Show as text, a trust change, the conversation
//! closing) aborts its load, and with it the helper (killed on drop), so
//! one begun under an earlier trust can't still draw the page with its
//! remote content; the token keeps a result that raced the abort out.

use std::collections::HashMap;

use cosmic::app::Task;
use futures::future::{AbortHandle, Abortable};
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::email::{self, OriginalBody, OriginalLink};
use neverlight_mail_core::trust::{self, Decision, TrustLevel, TrustedSender};
use neverlight_mail_html_view::protocol::{
    FromHelper, Mode, ModeName, Part, RemoteContent, Show, ToHelper,
};
use neverlight_mail_html_view::{Helper, locate};

use super::original::{CLOSE_WAIT, PAGE_SCALE, PAGE_WIDTH, Page, decode};
use super::{AppModel, Message};

/// How long a snapshot may take, start to finish.
const SNAPSHOT_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// One message's original in its card.
#[derive(Debug, Clone)]
pub enum InlineOriginal {
    /// Fetching, deciding and drawing: this load's token.
    Loading(u64),
    Shown {
        page: Page,
        links: Vec<OriginalLink>,
        remote: RemoteContent,
    },
    /// Core didn't show it: why (`Untrusted::message`).
    Asked(String),
    Failed(String),
    /// The reader's Show as text, for this opening.
    AsText,
}

/// Each card's original, by `inline_key`, and the loads under way.
#[derive(Default)]
pub struct InlineOriginals {
    shown: HashMap<String, InlineOriginal>,
    loads: HashMap<String, AbortHandle>,
    tokens: u64,
}

impl InlineOriginals {
    pub fn get(&self, account_id: &str, email_id: &str) -> Option<&InlineOriginal> {
        self.shown.get(&inline_key(account_id, email_id))
    }

    /// Set a card's state, aborting its load under way.
    fn put(&mut self, key: String, state: InlineOriginal) {
        if let Some(load) = self.loads.remove(&key) {
            load.abort();
        }
        self.shown.insert(key, state);
    }

    /// A load's result: kept only if it's the card's latest.
    fn finish(&mut self, key: String, token: u64, inline: InlineOriginal) {
        if matches!(self.shown.get(&key), Some(InlineOriginal::Loading(t)) if *t == token) {
            self.loads.remove(&key);
            self.shown.insert(key, inline);
        }
    }

    /// Keep the cards `keep` says, aborting the others' loads.
    fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.shown.retain(|key, _| keep(key));
        self.loads.retain(|key, load| {
            let kept = keep(key);
            if !kept {
                load.abort();
            }
            kept
        });
    }
}

fn inline_key(account_id: &str, email_id: &str) -> String {
    format!("{account_id}/{email_id}")
}

#[derive(Debug, Clone)]
pub enum TrustMsg {
    /// A card's or Settings' choice: `None` asks each time.
    Set {
        account_id: String,
        address: String,
        level: Option<TrustLevel>,
    },
    AsText {
        account_id: String,
        email_id: String,
    },
    LoadRemote {
        account_id: String,
        email_id: String,
    },
    /// What a load came to, with its token.
    Loaded {
        key: String,
        token: u64,
        inline: InlineOriginal,
    },
}

impl AppModel {
    pub(super) fn handle_trust(&mut self, msg: TrustMsg) -> Task<Message> {
        match msg {
            TrustMsg::Set {
                account_id,
                address,
                level,
            } => {
                let task = self.set_trust(&account_id, &address, level);
                let done = match level {
                    None => format!("{address}: asked each time"),
                    Some(TrustLevel::Original) => {
                        format!("{address}: always shown as the original")
                    }
                    Some(TrustLevel::OriginalAndRemote) => {
                        format!("{address}: always shown as the original, with remote content")
                    }
                };
                self.save_prefs(done);
                task
            }
            TrustMsg::AsText {
                account_id,
                email_id,
            } => {
                self.inline
                    .put(inline_key(&account_id, &email_id), InlineOriginal::AsText);
                Task::none()
            }
            TrustMsg::LoadRemote {
                account_id,
                email_id,
            } => {
                self.status_message =
                    "Remote content loaded: the sender can see that and when you read it".into();
                self.load_inline(&account_id, &email_id, RemoteContent::Allowed)
            }
            TrustMsg::Loaded { key, token, inline } => {
                self.inline.finish(key, token, inline);
                Task::none()
            }
        }
    }

    /// The account's trusted senders.
    pub(super) fn trust_list(&self, account_id: &str) -> &[TrustedSender] {
        self.prefs
            .trusted_senders
            .get(account_id)
            .map_or(&[], Vec::as_slice)
    }

    /// Change one address's trust (not saved), and decide the account's
    /// open cards again.
    pub(super) fn set_trust(
        &mut self,
        account_id: &str,
        address: &str,
        level: Option<TrustLevel>,
    ) -> Task<Message> {
        let list = self
            .prefs
            .trusted_senders
            .entry(account_id.to_string())
            .or_default();
        match level {
            Some(level) => trust::trust(list, address, level),
            None => trust::untrust(list, address),
        }
        if list.is_empty() {
            self.prefs.trusted_senders.remove(account_id);
        }
        let prefix = inline_key(account_id, "");
        self.inline.retain(|key| !key.starts_with(&prefix));
        let loaded: Vec<String> = self
            .conversation
            .iter()
            .filter(|e| e.loaded && e.summary.account_id == account_id)
            .map(|e| e.email_id.clone())
            .collect();
        cosmic::task::batch(
            loaded
                .iter()
                .map(|email_id| self.request_inline(account_id, email_id)),
        )
    }

    /// A loaded card's original, if its sender is trusted and it wasn't
    /// asked for already in this opening.
    pub(super) fn request_inline(&mut self, account_id: &str, email_id: &str) -> Task<Message> {
        let Some(entry) = self
            .conversation
            .iter()
            .find(|e| e.email_id == email_id && e.summary.account_id == account_id)
        else {
            return Task::none();
        };
        let Some(level) = trust::level_for(self.trust_list(account_id), &entry.summary.from) else {
            return Task::none();
        };
        if self.inline.get(account_id, email_id).is_some() {
            return Task::none();
        }
        let remote = match level {
            TrustLevel::Original => RemoteContent::Blocked,
            TrustLevel::OriginalAndRemote => RemoteContent::Allowed,
        };
        self.load_inline(account_id, email_id, remote)
    }

    /// Start a load (`remote` unless core says otherwise), replacing any.
    fn load_inline(
        &mut self,
        account_id: &str,
        email_id: &str,
        remote: RemoteContent,
    ) -> Task<Message> {
        let key = inline_key(account_id, email_id);
        let Some(helper) = locate() else {
            let why = format!(
                "no {} (the HTML view helper) installed",
                neverlight_mail_html_view::HELPER
            );
            self.inline.put(key, InlineOriginal::Failed(why));
            return Task::none();
        };
        let Some(client) = self.client_for_account(account_id) else {
            let why = "no connection".to_string();
            self.inline.put(key, InlineOriginal::Failed(why));
            return Task::none();
        };
        self.inline.tokens += 1;
        let token = self.inline.tokens;
        self.inline.put(key.clone(), InlineOriginal::Loading(token));
        let (abort, registration) = AbortHandle::new_pair();
        self.inline.loads.insert(key.clone(), abort);
        let load = Load {
            client,
            email_id: email_id.to_string(),
            helper,
            list: self.trust_list(account_id).to_vec(),
            remote,
        };
        cosmic::task::future(async move {
            match Abortable::new(load.run(), registration).await {
                Ok(inline) => Message::Trust(TrustMsg::Loaded { key, token, inline }),
                Err(_) => Message::Noop,
            }
        })
    }

    /// Keep only the conversation's cards' originals.
    pub(super) fn prune_inline(&mut self) {
        let keys: Vec<String> = self
            .conversation
            .iter()
            .map(|e| inline_key(&e.summary.account_id, &e.email_id))
            .collect();
        self.inline.retain(|key| keys.iter().any(|k| k == key));
    }
}

struct Load {
    client: JmapClient,
    email_id: String,
    helper: std::path::PathBuf,
    /// The list as it was asked with.
    list: Vec<TrustedSender>,
    /// Blocked, unless the trust or the reader allows it.
    remote: RemoteContent,
}

impl Load {
    async fn run(self) -> InlineOriginal {
        let original = match email::get_original(&self.client, &self.email_id).await {
            Ok(OriginalBody::Html(original)) => original,
            Ok(OriginalBody::NoHtml) => {
                return InlineOriginal::Failed("this message has no HTML".into());
            }
            Ok(OriginalBody::Unshowable(why)) => return InlineOriginal::Failed(why),
            Err(e) => return InlineOriginal::Failed(format!("fetch: {e}")),
        };
        let remote = match trust::decide(&self.list, &original) {
            Some(Decision::Show(TrustLevel::Original)) => self.remote,
            Some(Decision::Show(TrustLevel::OriginalAndRemote)) => RemoteContent::Allowed,
            Some(Decision::Ask(why)) => return InlineOriginal::Asked(why.message()),
            None => return InlineOriginal::AsText,
        };
        let links = original.links.clone();
        let show = Show {
            html: original.html,
            parts: original
                .parts
                .into_iter()
                .map(|p| Part {
                    content_id: p.content_id,
                    mime_type: p.mime_type,
                    data: p.data,
                })
                .collect(),
            remote,
            mode: Mode::Snapshot {
                width: PAGE_WIDTH,
                scale: PAGE_SCALE,
            },
        };
        let drawn = tokio::time::timeout(SNAPSHOT_WAIT, snapshot(&self.helper, show)).await;
        match drawn {
            Ok(Ok(page)) => InlineOriginal::Shown {
                page,
                links,
                remote,
            },
            Ok(Err(why)) => InlineOriginal::Failed(why),
            Err(_) => InlineOriginal::Failed("the HTML view helper took too long".into()),
        }
    }
}

/// One snapshot from a helper of its own, which is then closed.
async fn snapshot(path: &std::path::Path, show: Show) -> Result<Page, String> {
    let helper = Helper::start(path)
        .await
        .map_err(|e| format!("the HTML view helper: {e}"))?;
    if !helper.offers(ModeName::Snapshot) {
        return Err("the HTML view helper can't render a snapshot here".into());
    }
    let (mut requests, mut events) = helper.split();
    requests
        .send(&ToHelper::Show(show))
        .await
        .map_err(|e| format!("the HTML view helper: {e}"))?;
    let png = loop {
        match events.recv().await {
            Ok(Some(FromHelper::Snapshot { png, .. })) => break Ok(png),
            Ok(Some(FromHelper::Error { message })) => break Err(message),
            Ok(Some(_)) => {}
            Ok(None) => break Err("the HTML view helper stopped".to_string()),
            Err(e) => break Err(format!("the HTML view helper: {e}")),
        }
    };
    if let Err(e) = tokio::time::timeout(CLOSE_WAIT, requests.close())
        .await
        .unwrap_or(Ok(()))
    {
        log::debug!("html view helper close: {e}");
    }
    decode(png?).await
}

#[cfg(test)]
#[path = "trusted_tests.rs"]
mod tests;
