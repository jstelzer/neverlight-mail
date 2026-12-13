//! The message's original HTML (#36), in a window of the HTML view helper
//! (`crates/html-view`; on Linux, `apps/html-view-wpe`). A loaded message's
//! card has Show original; `O` shows the active message's (else the
//! newest). While it's open, the card's Load remote content (or `L`) shows it
//! again with remote content. One window at a time: showing another closes
//! it, and so does dropping `OriginalWindow`.

use cosmic::app::Task;
use futures::StreamExt;
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::email::{self, OriginalBody};
use neverlight_mail_core::mime::open_link;
use neverlight_mail_html_view::protocol::{
    FromHelper, Mode, ModeName, Part, RemoteContent, Show, ToHelper,
};
use neverlight_mail_html_view::{Helper, locate};
use tokio::sync::mpsc::{self, UnboundedReceiver};

use super::{AppModel, Message};

/// How long a helper gets to close before it's killed.
const CLOSE_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Debug, Clone)]
pub enum OriginalMsg {
    /// A card's Show original.
    Show(String),
    /// `O`: the active message's, else the newest.
    ShowActive,
    /// A card's Load remote content, or `L`.
    LoadRemote,
    /// What a showing sends back, with its number.
    Update(u64, Update),
}

#[derive(Debug, Clone)]
pub enum Update {
    /// Fetched and in its window.
    Shown,
    /// A link followed in the window.
    Link(String),
    /// The window was closed.
    Closed,
    /// No HTML, or it can't be shown (why).
    NoOriginal(String),
    Failed(String),
}

/// The window open now. Dropping it ends the showing: the helper is asked
/// to close.
pub struct OriginalWindow {
    session: u64,
    pub email_id: String,
    pub remote: RemoteContent,
    commands: mpsc::UnboundedSender<ToHelper>,
}

impl AppModel {
    pub(super) fn handle_original(&mut self, msg: OriginalMsg) -> Task<Message> {
        match msg {
            OriginalMsg::Show(email_id) => self.show_original(email_id),
            OriginalMsg::ShowActive => {
                let active = self
                    .active_conversation_id
                    .clone()
                    .or_else(|| self.conversation.last().map(|e| e.email_id.clone()));
                let Some(email_id) = active else {
                    self.status_message = "Open a conversation to show its original".into();
                    return Task::none();
                };
                self.show_original(email_id)
            }
            OriginalMsg::LoadRemote => {
                let Some(window) = self.original.as_mut() else {
                    return Task::none();
                };
                if window.remote == RemoteContent::Allowed {
                    return Task::none();
                }
                window.remote = RemoteContent::Allowed;
                // A closed channel means the showing ended; its update says why.
                let _ = window.commands.send(ToHelper::Remote {
                    remote: RemoteContent::Allowed,
                });
                self.status_message =
                    "Remote content loaded: the sender can see that and when you read it".into();
                Task::none()
            }
            OriginalMsg::Update(session, update) => {
                if self.original.as_ref().map(|w| w.session) != Some(session) {
                    return Task::none();
                }
                match update {
                    Update::Shown => {
                        self.status_message =
                            "The original is in its window; remote content is blocked".into();
                    }
                    Update::Link(url) => {
                        open_link(&url);
                        self.status_message = format!("Opened {url}");
                    }
                    Update::Closed => self.original = None,
                    Update::NoOriginal(why) => {
                        self.original = None;
                        self.status_message = format!("No original to show: {why}");
                    }
                    Update::Failed(why) => {
                        self.original = None;
                        self.status_message = format!("The original: {why}");
                    }
                }
                Task::none()
            }
        }
    }

    fn show_original(&mut self, email_id: String) -> Task<Message> {
        let Some(entry) = self.conversation.iter().find(|e| e.email_id == email_id) else {
            return Task::none();
        };
        let summary = &entry.summary;
        let Some(helper) = locate() else {
            self.status_message = format!(
                "Can't show the original: no {} (the HTML view helper) installed",
                neverlight_mail_html_view::HELPER
            );
            return Task::none();
        };
        let Some(client) = self
            .account_index(&summary.account_id)
            .and_then(|i| self.accounts[i].client.clone())
        else {
            self.status_message = "No connection — waiting for reconnect…".into();
            return Task::none();
        };
        let title = if summary.subject.is_empty() {
            "(no subject)".to_string()
        } else {
            summary.subject.clone()
        };
        self.original_sessions += 1;
        let session = self.original_sessions;
        let (commands, commands_rx) = mpsc::unbounded_channel();
        // Replacing an earlier one drops its sender, which closes it.
        self.original = Some(OriginalWindow {
            session,
            email_id: email_id.clone(),
            remote: RemoteContent::Blocked,
            commands,
        });
        self.status_message = "Loading the original…".into();
        let start = Start {
            client,
            email_id,
            helper,
            title,
        };
        let updates = cosmic::iced::stream::channel(8, async move |output| {
            run(start, commands_rx, output).await;
        });
        cosmic::task::stream(
            updates.map(move |update| Message::Original(OriginalMsg::Update(session, update))),
        )
    }
}

struct Start {
    client: JmapClient,
    email_id: String,
    helper: std::path::PathBuf,
    title: String,
}

/// One showing: fetch the original, start the helper, show it in a window,
/// then pass the app's requests in and the helper's events out until the
/// window closes or the app drops its `OriginalWindow`.
async fn run(
    start: Start,
    mut commands: UnboundedReceiver<ToHelper>,
    mut output: futures::channel::mpsc::Sender<Update>,
) {
    use futures::SinkExt;
    let original = match email::get_original(&start.client, &start.email_id).await {
        Ok(OriginalBody::Html(original)) => original,
        Ok(OriginalBody::NoHtml) => {
            let _ = output
                .send(Update::NoOriginal("this message has no HTML".into()))
                .await;
            return;
        }
        Ok(OriginalBody::Unshowable(why)) => {
            let _ = output.send(Update::NoOriginal(why)).await;
            return;
        }
        Err(e) => {
            let _ = output.send(Update::Failed(format!("fetch: {e}"))).await;
            return;
        }
    };
    if commands.is_closed() {
        return;
    }
    let helper = match Helper::start(&start.helper).await {
        Ok(helper) => helper,
        Err(e) => {
            let _ = output
                .send(Update::Failed(format!("the HTML view helper: {e}")))
                .await;
            return;
        }
    };
    if !helper.offers(ModeName::Window) {
        let _ = output
            .send(Update::Failed(
                "the HTML view helper can't open a window here (it needs a Wayland session)".into(),
            ))
            .await;
        return;
    }
    let (mut requests, mut events) = helper.split();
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
        remote: RemoteContent::Blocked,
        mode: Mode::Window { title: start.title },
    });
    if let Err(e) = requests.send(&show).await {
        let _ = output
            .send(Update::Failed(format!("the HTML view helper: {e}")))
            .await;
        return;
    }
    let _ = output.send(Update::Shown).await;
    // Read on a task of its own: a read cut off by select! would lose a line.
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let reader = tokio::spawn(async move {
        loop {
            let event = events.recv().await;
            let last = !matches!(event, Ok(Some(_)));
            if event_tx.send(event).is_err() || last {
                return;
            }
        }
    });
    loop {
        tokio::select! {
            command = commands.recv() => {
                // None: the app dropped the window.
                let Some(command) = command else { break };
                if let Err(e) = requests.send(&command).await {
                    let _ = output
                        .send(Update::Failed(format!("the HTML view helper: {e}")))
                        .await;
                    break;
                }
            }
            Some(event) = event_rx.recv() => {
                let (update, ended) = match event {
                    Ok(Some(FromHelper::Link { url })) => (Update::Link(url), Ended::No),
                    Ok(Some(FromHelper::Closed)) => (Update::Closed, Ended::Yes),
                    Ok(Some(FromHelper::Error { message })) => (Update::Failed(message), Ended::Yes),
                    Ok(Some(FromHelper::Hello { .. } | FromHelper::Snapshot { .. })) => continue,
                    Ok(None) => (Update::Failed("the HTML view helper stopped".into()), Ended::Yes),
                    Err(e) => (Update::Failed(format!("the HTML view helper: {e}")), Ended::Yes),
                };
                if output.send(update).await.is_err() || ended == Ended::Yes {
                    break;
                }
            }
        }
    }
    if let Err(e) = tokio::time::timeout(CLOSE_WAIT, requests.close())
        .await
        .unwrap_or(Ok(()))
    {
        log::debug!("html view helper close: {e}");
    }
    reader.abort();
}

/// Whether an event ends the showing.
#[derive(PartialEq, Eq)]
enum Ended {
    Yes,
    No,
}
