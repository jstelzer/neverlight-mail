//! Sending a draft, and discarding one (#10).

use serde_json::{Value, json};

use super::sweep::{self, Sweep};
use super::{AttachmentRefusal, DraftId, DraftSync, RespondsTo, push};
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
    /// The server refused the submission (#155).
    #[error("{0}")]
    Refused(SendRefusal),
    /// Its submission was canceled in another app (RFC 8621 §7: a canceled
    /// submission is never delivered), after its reply here was lost (#240).
    /// The outbox holds it as failed; retrying it sends it anyway. Carries
    /// the canceled submissions' IDs.
    #[error("Sending was canceled in another app; retry to send it anyway")]
    Canceled(Vec<String>),
    /// The server copy (its ID) was moved, or sent before the draft's last
    /// edits (#385). The outbox holds it as failed and lets go of that copy,
    /// so sending again, once the user has seen this, uploads a new one.
    #[error("The server copy changed. Check Sent first: sending again sends it as a new message")]
    CopyChanged(String),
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
            | Self::CopyChanged(_)
            | Self::BeingSent
            | Self::Refused(_)
            | Self::Canceled(_) => Recovery::Permanent,
        }
    }
}

/// Why the server refused to send a message (RFC 8621 §7.5), named so a
/// frontend can say so (#155). Each is for good: the draft is kept, and the
/// outbox holds the message as failed until it's changed or retried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendRefusal {
    /// The account may not send as this address (any more).
    ForbiddenFrom(String),
    /// The server won't use this address as the envelope sender.
    ForbiddenMailFrom(String),
    /// The account may not send mail at all; the server's reason, if given.
    ForbiddenToSend(Option<String>),
    /// More recipients than the server takes; its limit, if given.
    TooManyRecipients { max: Option<u64> },
    /// The server found no recipients to send to.
    NoRecipients,
    /// Recipients the server won't send to, as it listed them.
    InvalidRecipients(Vec<String>),
}

impl std::fmt::Display for SendRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ForbiddenFrom(from) => {
                write!(f, "The server doesn't let this account send as {from}")
            }
            Self::ForbiddenMailFrom(from) => {
                write!(f, "The server won't send with {from} as the sender")
            }
            Self::ForbiddenToSend(None) => {
                write!(f, "The server doesn't let this account send mail")
            }
            Self::ForbiddenToSend(Some(reason)) => {
                write!(f, "The server doesn't let this account send mail: {reason}")
            }
            Self::TooManyRecipients { max: Some(max) } => {
                write!(f, "Too many recipients: the server takes at most {max}")
            }
            Self::TooManyRecipients { max: None } => {
                write!(f, "Too many recipients for the server")
            }
            Self::NoRecipients => write!(f, "The server found no recipients"),
            Self::InvalidRecipients(addresses) if addresses.is_empty() => {
                write!(f, "The server refused a recipient")
            }
            Self::InvalidRecipients(addresses) => {
                write!(f, "The server refused: {}", addresses.join(", "))
            }
        }
    }
}

/// The refusal in an `EmailSubmission/set` response for `send`, if it's
/// one of RFC 8621's (§7.5). Any other refusal is left to `check_set`.
fn refusal(set: &Value, from: &str) -> Option<SendRefusal> {
    let err = set.get("notCreated")?.get("send")?;
    let text = |name: &str| err.get(name).and_then(Value::as_str).map(str::to_owned);
    let refusal = match err.get("type").and_then(Value::as_str)? {
        "forbiddenFrom" => SendRefusal::ForbiddenFrom(from.to_owned()),
        "forbiddenMailFrom" => SendRefusal::ForbiddenMailFrom(from.to_owned()),
        "forbiddenToSend" => SendRefusal::ForbiddenToSend(text("description")),
        "tooManyRecipients" => SendRefusal::TooManyRecipients {
            max: err.get("maxRecipients").and_then(Value::as_u64),
        },
        "noRecipients" => SendRefusal::NoRecipients,
        "invalidRecipients" => SendRefusal::InvalidRecipients(
            err.get("invalidRecipients")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
        ),
        _ => return None,
    };
    Some(refusal)
}

/// What a sent message becomes: out of Drafts, into Sent, no longer a
/// draft, read. A submission applies it (`onSuccessUpdateEmail`); the
/// outbox applies it to a copy that was sent but kept as a draft (#155).
pub(super) fn sent_patch(mailboxes: SendMailboxes<'_>) -> Value {
    json!({
        (format!("mailboxIds/{}", mailboxes.drafts)): null,
        (format!("mailboxIds/{}", mailboxes.sent)): true,
        "keywords/$draft": null,
        "keywords/$seen": true,
    })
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
    let ready = push_for_sending(client, cache, id, identities, mailboxes).await?;
    submit_pushed(client, cache, id, ready, mailboxes, None).await
}

/// A draft pushed for sending: its server copy, and who sends it.
pub(super) struct Pushed {
    email_id: String,
    identity_id: String,
    from: String,
    account_id: String,
    responds_to: Option<RespondsTo>,
}

impl Pushed {
    /// The server copy that's sent.
    pub(super) fn email_id(&self) -> &str {
        &self.email_id
    }
}

/// [`send`]'s first half: check the draft and push it. The outbox renews
/// its claim between the halves (#258).
pub(super) async fn push_for_sending(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
    identities: &[Identity],
    mailboxes: SendMailboxes<'_>,
) -> Result<Pushed, SendError> {
    let Some(saved) = cache.load_draft(id.clone()).await? else {
        return Err(SendError::NoDraft(id.as_str().to_owned()));
    };
    let to = parse_address_list(&saved.draft.to).map_err(SendError::Recipients)?;
    let cc = parse_address_list(&saved.draft.cc).map_err(SendError::Recipients)?;
    let bcc = parse_address_list(&saved.draft.bcc).map_err(SendError::Recipients)?;
    if to.is_empty() && cc.is_empty() && bcc.is_empty() {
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
    let email_id = match push(client, cache, id, mailboxes.drafts)
        .await?
        .map(|pushed| pushed.sync)
    {
        Some(DraftSync::Synced { server_email_id } | DraftSync::Behind { server_email_id }) => {
            server_email_id
        }
        Some(DraftSync::LocalOnly) | None => {
            return Err(SendError::NoDraft(id.as_str().to_owned()));
        }
    };
    Ok(Pushed {
        email_id,
        identity_id: identity.id.clone(),
        from: from.to_owned(),
        account_id: saved.draft.account_id,
        responds_to: saved.draft.responds_to,
    })
}

/// [`send`]'s second half: submit the pushed copy, move it to Sent, and
/// delete the local draft. With `if_in_state`, the submission is made only
/// if the server's `EmailSubmission` state is still that one (#266):
/// otherwise it's refused, `stateMismatch`.
pub(super) async fn submit_pushed(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
    pushed: Pushed,
    mailboxes: SendMailboxes<'_>,
    if_in_state: Option<String>,
) -> Result<String, SendError> {
    let Pushed {
        email_id,
        identity_id,
        from,
        account_id,
        responds_to,
    } = pushed;
    let from = from.as_str();
    let mut args = json!({
        "create": { "send": { "identityId": identity_id, "emailId": email_id } },
        "onSuccessUpdateEmail": { "#send": sent_patch(mailboxes) },
    });
    if let Some(state) = if_in_state {
        args["ifInState"] = json!(state);
    }
    let submit = client.method("EmailSubmission/set", args, "s");
    let resp = client.call(vec![submit]).await?;
    let set = response(&resp, "s", "EmailSubmission/set")?;
    if let Some(refused) = refusal(set, from) {
        return Err(SendError::Refused(refused));
    }
    match check_set(set, "EmailSubmission/set") {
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
    // The draft's copies a push left (#296): the sent one stays. Failing
    // leaves them noted for push_pending; the message is sent either way.
    let unswept = cache.unswept_draft_copies(id.clone()).await?;
    if !unswept.is_empty()
        && let Err(e) = sweep::own_copies(client, cache, id, &unswept, Some(&email_id), None).await
    {
        log::warn!("Sent; its draft's other copies are left for later: {e}");
    }
    // Sent: the server copy is the sent message now, so it isn't destroyed.
    // The next new message starts on this From (#152); failing to note it
    // doesn't unsend anything.
    if let Err(e) = cache.record_sent_from(account_id, from.to_owned()).await {
        log::warn!("Couldn't remember the From address just sent from: {e}");
    }
    cache.discard_draft(id.clone()).await?;
    if let Some(original) = &responds_to {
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

/// Delete a draft here, then its server copies: the recorded one, and any
/// a push left (#296). Each is read first and destroyed only if it's still
/// a draft: one sent meanwhile, from another device or by a send whose
/// reply was lost, stays sent. Offline, the local draft still goes; the
/// server copy stays in Drafts, where it can be deleted like any message,
/// and copies a push left are swept by the next `push_pending`.
pub async fn discard(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
) -> Result<Discarded, CacheError> {
    let recorded = cache.discard_draft(id.clone()).await?;
    let unswept = cache.unswept_draft_copies(id.clone()).await?;
    let copies = Sweep {
        copies: recorded.iter().cloned().collect(),
        own: unswept.into_iter().map(|c| c.message_id).collect(),
        keep: None,
    };
    match sweep::sweep(client, &copies).await {
        Ok(_) => {
            cache.draft_copies_swept(id.clone(), None).await?;
            Ok(Discarded::Everywhere)
        }
        Err(e) => match recorded {
            Some(server_email_id) => Ok(Discarded::ServerCopyLeft {
                server_email_id,
                failure: e.into(),
            }),
            None => {
                log::warn!("Discarded; copies a push left are swept later: {e}");
                Ok(Discarded::Everywhere)
            }
        },
    }
}

#[cfg(test)]
#[path = "send_tests.rs"]
mod tests;
