//! One showing of a message's original: a task that fetches it, starts the
//! helper, shows it, then sends the app's requests on and its events back.
//! Dropping the request sender ends it: the helper is asked to close, and
//! killed if it doesn't.

use std::path::PathBuf;
use std::time::Duration;

use image::DynamicImage;
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::config::OriginalPlace;
use neverlight_mail_core::email::{self, OriginalBody, OriginalLink};
use neverlight_mail_core::trust::{self, Decision, TrustLevel, TrustedSender};
use neverlight_mail_html_view::protocol::{
    FromHelper, Mode, ModeName, Part, RemoteContent, Show, ToHelper,
};
use neverlight_mail_html_view::{Events, Helper};
use tokio::process::ChildStdout;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use super::place::Snap;
use crate::app::BgResult;

/// How long a helper gets to close before it's killed.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

pub struct Start {
    pub session: u64,
    pub client: JmapClient,
    pub email_id: String,
    pub helper: PathBuf,
    pub place: OriginalPlace,
    pub title: String,
    pub snap: Snap,
    pub remote: RemoteContent,
    /// Shown by itself for a trusted sender (#215): the account's list, so
    /// the fetched original is shown only if core decides it may be, and
    /// with remote content only at that level.
    pub trusted: Option<Vec<TrustedSender>>,
}

/// What a session sends back, tagged with its number: a later session's
/// replace it, and an earlier one's are dropped.
pub struct OriginalUpdate {
    pub session: u64,
    pub update: Update,
}

pub enum Update {
    /// Fetched and handed to the helper: its links, and whether remote
    /// content was allowed.
    Shown {
        links: Vec<OriginalLink>,
        remote: RemoteContent,
    },
    /// A trusted sender's message that isn't shown by itself: why (core
    /// `Untrusted::message`), or `None` when its sender isn't trusted.
    NotTrusted(Option<String>),
    /// The message has no HTML to show, or it can't be shown (why).
    NoOriginal(String),
    /// A snapshot, decoded.
    Page(DynamicImage),
    /// A link followed in the window.
    Link(String),
    /// The window was closed.
    Closed,
    Failed(String),
}

pub fn spawn(start: Start, commands: UnboundedReceiver<ToHelper>, tx: UnboundedSender<BgResult>) {
    tokio::spawn(run(start, commands, tx));
}

async fn run(
    start: Start,
    mut commands: UnboundedReceiver<ToHelper>,
    tx: UnboundedSender<BgResult>,
) {
    let session = start.session;
    let send = |update| {
        let _ = tx.send(BgResult::Original(OriginalUpdate { session, update }));
    };
    let original = match email::get_original(&start.client, &start.email_id).await {
        Ok(OriginalBody::Html(original)) => original,
        Ok(OriginalBody::NoHtml) => {
            return send(Update::NoOriginal("this message has no HTML".into()));
        }
        Ok(OriginalBody::Unshowable(why)) => return send(Update::NoOriginal(why)),
        Err(e) => return send(Update::Failed(format!("fetch: {e}"))),
    };
    let remote = match &start.trusted {
        None => start.remote,
        Some(list) => match trust::decide(list, &original) {
            Some(Decision::Show(TrustLevel::Original)) => RemoteContent::Blocked,
            Some(Decision::Show(TrustLevel::OriginalAndRemote)) => RemoteContent::Allowed,
            Some(Decision::Ask(why)) => return send(Update::NotTrusted(Some(why.message()))),
            None => return send(Update::NotTrusted(None)),
        },
    };
    if commands.is_closed() {
        return;
    }
    let helper = match Helper::start(&start.helper).await {
        Ok(helper) => helper,
        Err(e) => return send(Update::Failed(format!("the HTML view helper: {e}"))),
    };
    let (mode, name) = match start.place {
        OriginalPlace::Window => (Mode::Window { title: start.title }, ModeName::Window),
        OriginalPlace::Inline => (
            Mode::Snapshot {
                width: start.snap.width,
                scale: start.snap.scale,
            },
            ModeName::Snapshot,
        ),
    };
    if !helper.offers(name) {
        return send(Update::Failed(format!(
            "the HTML view helper can't show a {} here",
            match name {
                ModeName::Window => "window",
                ModeName::Snapshot => "snapshot",
            }
        )));
    }
    let (mut requests, events) = helper.split();
    let show = ToHelper::Show(Show {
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
        mode,
    });
    // Closed while the helper started (a trust lowered, the conversation
    // left): nothing is shown, so nothing remote loads.
    if commands.is_closed() {
        return;
    }
    if let Err(e) = requests.send(&show).await {
        return send(Update::Failed(format!("the HTML view helper: {e}")));
    }
    send(Update::Shown {
        links: original.links,
        remote,
    });
    let reader = tokio::spawn(relay(session, events, tx.clone()));
    while let Some(command) = commands.recv().await {
        if let Err(e) = requests.send(&command).await {
            send(Update::Failed(format!("the HTML view helper: {e}")));
            break;
        }
    }
    // Closed by the app, or the helper stopped reading: either way it's done.
    if let Err(e) = tokio::time::timeout(CLOSE_WAIT, requests.close())
        .await
        .unwrap_or(Ok(()))
    {
        log::debug!("html view helper close: {e}");
    }
    reader.abort();
}

/// The helper's events, to the app. A snapshot is decoded here, off the
/// main loop: a long page is a big image.
async fn relay(
    session: u64,
    mut events: Events<tokio::io::BufReader<ChildStdout>>,
    tx: UnboundedSender<BgResult>,
) {
    let send = |update| {
        tx.send(BgResult::Original(OriginalUpdate { session, update }))
            .is_ok()
    };
    loop {
        let update = match events.recv().await {
            Ok(Some(FromHelper::Snapshot { png, .. })) => {
                match tokio::task::spawn_blocking(move || image::load_from_memory(&png)).await {
                    Ok(Ok(page)) => Update::Page(page),
                    Ok(Err(e)) => Update::Failed(format!("the snapshot: {e}")),
                    Err(e) => Update::Failed(format!("the snapshot: {e}")),
                }
            }
            Ok(Some(FromHelper::Link { url })) => Update::Link(url),
            Ok(Some(FromHelper::Closed)) => Update::Closed,
            Ok(Some(FromHelper::Error { message })) => Update::Failed(message),
            Ok(Some(FromHelper::Hello { .. })) => continue,
            Ok(None) => Update::Failed("the HTML view helper stopped".into()),
            Err(e) => Update::Failed(format!("the HTML view helper: {e}")),
        };
        let ended = matches!(update, Update::Failed(_));
        if !send(update) || ended {
            return;
        }
    }
}
