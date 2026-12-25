//! Reconciling with the server before sending (#155, #240, #266): whether
//! a copy was already sent, and the state a submission is made in.

use serde_json::json;

use super::send::sent_patch;
use super::{DraftId, SendError, SendMailboxes};
use crate::engine::client::JmapClient;
use crate::engine::error::{JmapError, MethodErrorKind, check_set, response};
use crate::engine::store::CacheHandle;

/// Whether the server copy `email_id` was sent, so sending it again would
/// send it twice. Its state says so first: a send moves it to Sent and
/// clears `$draft`. A copy still a draft in Drafts, or gone, may have been
/// sent anyway, if the submission's reply was lost and the server applied
/// those changes late or not at all, so the submissions decide (#155); a
/// sent copy kept as a draft is then moved to Sent. A different move
/// without a live submission leaves the local draft for review (#385).
///
/// A submission canceled in another app was never delivered, so it isn't
/// a send (#240). Canceled ones only, any not yet reported: `Canceled`, and
/// the outbox shows the message failed. Once reported, they're seen, and a
/// retry sends the message.
pub(super) async fn already_sent(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
    email_id: &str,
    mailboxes: SendMailboxes<'_>,
) -> Result<bool, SendError> {
    let copy = copy_state(client, email_id, mailboxes.drafts).await?;
    if let Copy::Filed(mailbox_ids) = &copy
        && mailbox_ids[mailboxes.sent] == true
    {
        return Ok(true);
    }
    let (submissions, _) = submissions(client, email_id).await?;
    match submissions {
        Submissions::None => match copy {
            Copy::Moved | Copy::Filed(_) => Err(SendError::CopyChanged(email_id.to_owned())),
            Copy::Draft | Copy::Gone => Ok(false),
        },
        Submissions::Canceled(canceled) => {
            let seen = cache.outbox_canceled_seen(id.clone()).await?;
            match canceled.iter().all(|s| seen.contains(s)) {
                true => Ok(false),
                false => Err(SendError::Canceled(canceled)),
            }
        }
        Submissions::Live => {
            log::info!("{email_id} was submitted despite its copy being outside Sent");
            if copy == Copy::Draft {
                mark_sent(client, email_id, mailboxes).await;
            }
            Ok(true)
        }
    }
}

/// Where a server copy stands, as far as sending goes.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Copy {
    /// Still a draft in Drafts.
    Draft,
    /// A draft moved out of Drafts, for example to Trash.
    Moved,
    /// No longer marked as a draft. Only a copy in Sent confirms a send.
    Filed(serde_json::Value),
    Gone,
}

pub(super) async fn copy_state(
    client: &JmapClient,
    email_id: &str,
    drafts_mailbox: &str,
) -> Result<Copy, JmapError> {
    let call = client.method(
        "Email/get",
        json!({ "ids": [email_id], "properties": ["keywords", "mailboxIds"] }),
        "g",
    );
    let resp = client.call(vec![call]).await?;
    let got = response(&resp, "g", "Email/get")?;
    let Some(copy) = got["list"].as_array().and_then(|l| l.first()) else {
        return Ok(Copy::Gone);
    };
    let is_draft = copy["keywords"]["$draft"].as_bool() == Some(true);
    let in_drafts = copy["mailboxIds"][drafts_mailbox].as_bool() == Some(true);
    Ok(match (is_draft, in_drafts) {
        (true, true) => Copy::Draft,
        (true, false) => Copy::Moved,
        (false, _) => Copy::Filed(copy["mailboxIds"].clone()),
    })
}

/// What [`guard`] found.
pub(super) enum Guard {
    /// It was submitted: it's sent.
    Sent,
    /// It isn't, as of this `EmailSubmission` state: submit with it as
    /// `ifInState`. `None` when the server can't say.
    Clear(Option<String>),
}

/// The last check before submitting `email_id` (#266): its submissions,
/// read with the state the submission is then made in. Submitted, it's
/// sent (and its copy moved to Sent). Canceled and not yet reported: as
/// [`already_sent`] says.
pub(super) async fn guard(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
    email_id: &str,
    mailboxes: SendMailboxes<'_>,
) -> Result<Guard, SendError> {
    let (submissions, state) = submissions(client, email_id).await?;
    match submissions {
        Submissions::None => Ok(Guard::Clear(state)),
        Submissions::Canceled(canceled) => {
            let seen = cache.outbox_canceled_seen(id.clone()).await?;
            match canceled.iter().all(|s| seen.contains(s)) {
                true => Ok(Guard::Clear(state)),
                false => Err(SendError::Canceled(canceled)),
            }
        }
        Submissions::Live => {
            mark_sent(client, email_id, mailboxes).await;
            Ok(Guard::Sent)
        }
    }
}

/// What the server holds of `email_id`'s submissions.
#[derive(Debug, PartialEq, Eq)]
enum Submissions {
    /// None, or the server can't say.
    None,
    /// Every one canceled (`undoStatus` `canceled`); their IDs.
    Canceled(Vec<String>),
    /// At least one `pending` or `final`: it's sent, or will be.
    Live,
}

/// `email_id`'s submissions and their `undoStatus`, with
/// the server's `EmailSubmission` state before the query. A server that
/// can't be asked (no `EmailSubmission/query`, or no `emailIds` filter)
/// answers `None` and no state, leaving it to the copy's state as before;
/// any other failure is returned, so a message isn't sent while that's
/// unknown.
async fn submissions(
    client: &JmapClient,
    email_id: &str,
) -> Result<(Submissions, Option<String>), JmapError> {
    let query = client.method(
        "EmailSubmission/query",
        json!({ "filter": { "emailIds": [email_id] } }),
        "q",
    );
    let get = client.method(
        "EmailSubmission/get",
        json!({
            "#ids": JmapClient::result_ref("q", "EmailSubmission/query", "/ids"),
            "properties": ["undoStatus"],
        }),
        "g",
    );
    let (state, resp) = match client
        .call_from_state("EmailSubmission/get", vec![query, get])
        .await
    {
        Ok(pair) => pair,
        Err(JmapError::Method {
            kind: MethodErrorKind::UnknownMethod | MethodErrorKind::UnsupportedFilter,
            ..
        }) => {
            log::info!("The server can't list submissions; the copy's state decides");
            return Ok((Submissions::None, None));
        }
        Err(e) => return Err(e),
    };
    let got = response(&resp, "g", "EmailSubmission/get")?;
    let state = Some(state);
    let list = got["list"].as_array().cloned().unwrap_or_default();
    if list.is_empty() {
        return Ok((Submissions::None, state));
    }
    let mut canceled = Vec::new();
    for submission in &list {
        let (Some(id), Some("canceled")) =
            (submission["id"].as_str(), submission["undoStatus"].as_str())
        else {
            // pending, final, or a status this doesn't know: a send.
            return Ok((Submissions::Live, state));
        };
        canceled.push(id.to_owned());
    }
    Ok((Submissions::Canceled(canceled), state))
}

/// Make a sent copy what a submission would have: in Sent, not a draft.
/// It's sent either way, so a failure is logged, not returned.
async fn mark_sent(client: &JmapClient, email_id: &str, mailboxes: SendMailboxes<'_>) {
    let result = async {
        let update = client.method(
            "Email/set",
            json!({ "update": { (email_id): sent_patch(mailboxes) } }),
            "m",
        );
        let resp = client.call(vec![update]).await?;
        check_set(response(&resp, "m", "Email/set")?, "Email/set")
    }
    .await;
    if let Err(e) = result {
        log::warn!("{email_id} was sent, but moving it to Sent failed: {e}");
    }
}
