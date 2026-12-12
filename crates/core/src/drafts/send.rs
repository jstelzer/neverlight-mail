//! Sending a draft, and discarding one (#10).

use serde_json::json;

use super::{AttachmentRefusal, DraftId, DraftSync, RespondsTo, destroy_server_copy, push};
use crate::engine::address::parse_address_list;
use crate::engine::client::{JmapClient, MethodCall};
use crate::engine::error::{Failure, JmapError, Recovery, SetErrorKind, check_set, response};
use crate::engine::store::{CacheError, CacheHandle};
use crate::engine::submit::{Identity, identity_for_sending};

/// Why a draft wasn't sent.
#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// A recipient isn't an address yet; the text says which.
    #[error("{0}")]
    Recipients(String),
    #[error("Add a recipient before sending")]
    NoRecipients,
    #[error("Choose a sender address before sending")]
    NoSender,
    /// No identity on the server allows sending as this address.
    #[error("No sending identity on the server allows {0}")]
    NoIdentity(String),
    #[error("No draft {0}")]
    NoDraft(String),
    /// The outbox is sending it right now (#11).
    #[error("It's being sent")]
    BeingSent,
    #[error(transparent)]
    Api(#[from] JmapError),
}

impl SendError {
    pub fn recovery(&self) -> Recovery {
        match self {
            Self::Api(e) => e.recovery(),
            Self::Recipients(_)
            | Self::NoRecipients
            | Self::NoSender
            | Self::NoIdentity(_)
            | Self::NoDraft(_)
            | Self::BeingSent => Recovery::Permanent,
        }
    }
}

impl From<CacheError> for SendError {
    fn from(e: CacheError) -> Self {
        Self::Api(e.into())
    }
}

impl From<SendError> for Failure {
    fn from(e: SendError) -> Self {
        Self {
            recovery: e.recovery(),
            message: e.to_string(),
        }
    }
}

/// The account's mailboxes a send moves the message between.
#[derive(Debug, Clone, Copy)]
pub struct SendMailboxes<'a> {
    pub drafts: &'a str,
    pub sent: &'a str,
}

/// Send a saved draft from its From address, with the identity in
/// `identities` that allows it (an exact match or a `*@domain` one).
/// Recipients must all be addresses by now. The draft is pushed (so its
/// server copy, attachments included, is what goes out), submitted, and moved
/// from Drafts to Sent; then the local draft is deleted. Returns the sent
/// email's ID.
pub async fn send(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
    identities: &[Identity],
    mailboxes: SendMailboxes<'_>,
) -> Result<String, SendError> {
    let Some(saved) = cache.load_draft(id.clone()).await? else {
        return Err(SendError::NoDraft(id.as_str().to_owned()));
    };
    let to = parse_address_list(&saved.draft.to).map_err(SendError::Recipients)?;
    let cc = parse_address_list(&saved.draft.cc).map_err(SendError::Recipients)?;
    if to.is_empty() && cc.is_empty() {
        return Err(SendError::NoRecipients);
    }
    let from = saved.draft.from.trim();
    if from.is_empty() {
        return Err(SendError::NoSender);
    }
    let Some(identity) = identity_for_sending(identities, from) else {
        return Err(SendError::NoIdentity(from.to_owned()));
    };

    // The copy pushed now is the one sent, even if compose saves again
    // meanwhile.
    let email_id = match push(client, cache, id, mailboxes.drafts).await? {
        Some(DraftSync::Synced { server_email_id } | DraftSync::Behind { server_email_id }) => {
            server_email_id
        }
        Some(DraftSync::LocalOnly) | None => {
            return Err(SendError::NoDraft(id.as_str().to_owned()));
        }
    };
    let submit = client.method(
        "EmailSubmission/set",
        json!({
            "create": { "send": { "identityId": identity.id, "emailId": email_id } },
            "onSuccessUpdateEmail": {
                "#send": {
                    (format!("mailboxIds/{}", mailboxes.drafts)): null,
                    (format!("mailboxIds/{}", mailboxes.sent)): true,
                    "keywords/$draft": null,
                    "keywords/$seen": true,
                },
            },
        }),
        "s",
    );
    let resp = client.call(vec![submit]).await?;
    match check_set(
        response(&resp, "s", "EmailSubmission/set")?,
        "EmailSubmission/set",
    ) {
        Err(JmapError::SetFailed {
            kind: SetErrorKind::TooLarge,
            ..
        }) => {
            return Err(JmapError::from(AttachmentRefusal::RefusedByServer {
                what: "the message for sending".into(),
            })
            .into());
        }
        other => other?,
    }
    // Sent: the server copy is the sent message now, so it isn't destroyed.
    // The next new message starts on this From (#152); failing to note it
    // doesn't unsend anything.
    if let Err(e) = cache
        .record_sent_from(saved.draft.account_id.clone(), from.to_owned())
        .await
    {
        log::warn!("Couldn't remember the From address just sent from: {e}");
    }
    cache.discard_draft(id.clone()).await?;
    if let Some(original) = &saved.draft.responds_to {
        mark_original(client, original).await;
    }
    Ok(email_id)
}

/// Set `$answered` or `$forwarded` on the message a sent draft answered
/// (#102). Its own request, after the send succeeded: in one request with
/// the submission, it would run even if the submission failed. The message
/// is sent either way, so a failure here is logged, not returned; an
/// original deleted meanwhile (`notFound`) is expected.
async fn mark_original(client: &JmapClient, original: &RespondsTo) {
    let result = async {
        let update = mark_original_call(client, original);
        let resp = client.call(vec![update]).await?;
        check_set(response(&resp, "m", "Email/set")?, "Email/set")
    }
    .await;
    match result {
        Ok(()) => {}
        Err(JmapError::SetFailed {
            kind: SetErrorKind::NotFound,
            ..
        }) => log::info!(
            "Sent; the message it answered ({}) is gone, so it isn't marked",
            original.email_id()
        ),
        Err(e) => log::warn!(
            "Sent, but marking {} {} failed: {e}",
            original.email_id(),
            original.keyword()
        ),
    }
}

fn mark_original_call(client: &JmapClient, original: &RespondsTo) -> MethodCall {
    client.method(
        "Email/set",
        json!({
            "update": {
                (original.email_id()): { (format!("keywords/{}", original.keyword())): true },
            },
        }),
        "m",
    )
}

/// What [`discard`] did.
#[derive(Debug)]
pub enum Discarded {
    /// Gone here, and its server copy, if it had one, is gone too.
    Everywhere,
    /// Gone here, but its server copy couldn't be destroyed and stays in
    /// Drafts.
    ServerCopyLeft {
        server_email_id: String,
        failure: Failure,
    },
}

/// Delete a draft here, then its server copy. Offline, the local draft
/// still goes; the server copy stays in Drafts, where it can be deleted
/// like any message.
pub async fn discard(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
) -> Result<Discarded, CacheError> {
    let Some(server_email_id) = cache.discard_draft(id.clone()).await? else {
        return Ok(Discarded::Everywhere);
    };
    match destroy_server_copy(client, &server_email_id).await {
        Ok(()) => Ok(Discarded::Everywhere),
        Err(e) => Ok(Discarded::ServerCopyLeft {
            server_email_id,
            failure: e.into(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::drafts::{Draft, SavedDraft};
    use crate::engine::session::JmapSession;

    /// A client whose every request fails before leaving the machine (no
    /// retries): anything that reaches the network is an error.
    fn offline_client() -> JmapClient {
        let session = JmapSession {
            supports_submission: true,
            ..JmapSession::for_test("not a url")
        };
        JmapClient::new("not a url".into(), &session, "Bearer x".into()).expect("client")
    }

    /// A catch-all identity: it allows any address at the domain.
    fn identities() -> Vec<Identity> {
        vec![Identity {
            id: "I1".into(),
            name: "Me".into(),
            email: "*@example.com".into(),
            may_delete: false,
        }]
    }

    async fn saved(cache: &CacheHandle, to: &str) -> DraftId {
        saved_from(cache, "me@example.com", to).await
    }

    async fn saved_from(cache: &CacheHandle, from: &str, to: &str) -> DraftId {
        let draft = Draft {
            id: DraftId::new(),
            account_id: "acct".into(),
            from: from.into(),
            to: to.into(),
            cc: String::new(),
            subject: "s".into(),
            body: "b".into(),
            in_reply_to: None,
            references: None,
            responds_to: None,
        };
        cache.save_draft(draft.clone()).await.expect("save");
        draft.id
    }

    const MAILBOXES: SendMailboxes<'static> = SendMailboxes {
        drafts: "mb-drafts",
        sent: "mb-sent",
    };

    #[tokio::test]
    async fn unfinished_recipients_stop_a_send_before_the_server() {
        let cache = CacheHandle::open_in_memory().expect("cache");
        let client = offline_client();
        let half = saved(&cache, "Bob <bob@example.com>, jo").await;
        let none = saved(&cache, " ").await;
        let no_sender = saved_from(&cache, "", "bob@example.com").await;
        let elsewhere = saved_from(&cache, "me@elsewhere.test", "bob@example.com").await;
        let ids = identities();

        let err = send(&client, &cache, &half, &ids, MAILBOXES).await;
        assert!(matches!(err, Err(SendError::Recipients(_))), "{err:?}");
        let err = send(&client, &cache, &none, &ids, MAILBOXES).await;
        assert!(matches!(err, Err(SendError::NoRecipients)), "{err:?}");
        let err = send(&client, &cache, &no_sender, &ids, MAILBOXES).await;
        assert!(matches!(err, Err(SendError::NoSender)), "{err:?}");
        let err = send(&client, &cache, &elsewhere, &ids, MAILBOXES).await;
        assert!(
            matches!(err, Err(SendError::NoIdentity(ref a)) if a == "me@elsewhere.test"),
            "{err:?}"
        );
        let gone = send(&client, &cache, &DraftId::new(), &ids, MAILBOXES).await;
        assert!(matches!(gone, Err(SendError::NoDraft(_))), "{gone:?}");

        let kept: Option<SavedDraft> = cache.load_draft(half).await.expect("load");
        assert_eq!(kept.map(|d| d.sync), Some(DraftSync::LocalOnly));
    }

    #[tokio::test]
    async fn an_attachment_over_the_servers_limit_stops_the_send_before_any_upload() {
        let cache = CacheHandle::open_in_memory().expect("cache");
        let id = saved(&cache, "bob@example.com").await;
        let photo = crate::engine::models::AttachmentData {
            filename: "photo.jpg".into(),
            mime_type: "image/jpeg".into(),
            data: vec![0; 2048],
        };
        cache
            .set_draft_attachments(id.clone(), vec![photo])
            .await
            .expect("attach");
        // An offline client: had the check not stopped it, the upload would
        // fail as a transport error instead.
        let session = JmapSession {
            supports_submission: true,
            max_size_upload: Some(1024),
            ..JmapSession::for_test("not a url")
        };
        let client =
            JmapClient::new("not a url".into(), &session, "Bearer x".into()).expect("client");

        let err = send(&client, &cache, &id, &identities(), MAILBOXES).await;
        let Err(SendError::Api(JmapError::Attachments(refusal))) = err else {
            panic!("{err:?}");
        };
        assert_eq!(
            refusal,
            AttachmentRefusal::FileTooLarge {
                filename: "photo.jpg".into(),
                size: 2048,
                limit: 1024
            }
        );
    }

    #[test]
    fn sending_a_reply_marks_the_original_answered_and_a_forward_forwarded() {
        let client = offline_client();
        let reply = RespondsTo::Reply {
            email_id: "M1".into(),
        };
        let forward = RespondsTo::Forward {
            email_id: "M2".into(),
        };
        let MethodCall(name, args, _) = mark_original_call(&client, &reply);
        assert_eq!(name, "Email/set");
        assert_eq!(
            args["update"],
            json!({ "M1": { "keywords/$answered": true } })
        );
        let MethodCall(_, args, _) = mark_original_call(&client, &forward);
        assert_eq!(
            args["update"],
            json!({ "M2": { "keywords/$forwarded": true } })
        );
    }

    #[tokio::test]
    async fn a_failed_send_keeps_the_draft() {
        let cache = CacheHandle::open_in_memory().expect("cache");
        let id = saved(&cache, "bob@example.com").await;
        let err = send(&offline_client(), &cache, &id, &identities(), MAILBOXES).await;
        assert!(matches!(err, Err(SendError::Api(_))), "{err:?}");
        let kept = cache.load_draft(id).await.expect("load").expect("kept");
        assert_eq!(
            kept.draft.from, "me@example.com",
            "the From as typed, not *@example.com"
        );
    }

    #[tokio::test]
    async fn discarding_offline_still_deletes_the_local_draft() {
        let cache = CacheHandle::open_in_memory().expect("cache");
        let client = offline_client();
        let never_pushed = saved(&cache, "bob@example.com").await;
        assert!(matches!(
            discard(&client, &cache, &never_pushed).await,
            Ok(Discarded::Everywhere)
        ));
        assert!(
            cache
                .load_draft(never_pushed)
                .await
                .expect("load")
                .is_none()
        );
    }
}
