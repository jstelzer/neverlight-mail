//! The message's original HTML (#36), through the HTML view helper
//! (`crates/html-view`; on Linux, `apps/html-view-wpe`). A loaded message's
//! card has Show original; `O` shows the active message's (else the newest).
//!
//! First in a dialog: the helper's snapshot of the page, a picture, under a
//! banner that says whether remote content is loaded, with Load remote
//! content (or `L`), the message's links listed under it. Open in a window
//! goes a step further: the helper's own window, a page that can be clicked,
//! with remote content as it was. While a window is open, the card offers
//! Load remote content. One showing at a time: another, or Close, ends it,
//! and so does dropping `Showing`.

use cosmic::app::Task;
use cosmic::widget::image;
use futures::StreamExt;
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::email::{self, OriginalBody, OriginalLink};
use neverlight_mail_core::mime::open_link;
use neverlight_mail_html_view::protocol::{
    FromHelper, Mode, ModeName, Part, RemoteContent, Show, ToHelper,
};
use neverlight_mail_html_view::{Helper, locate};
use tokio::sync::mpsc::{self, UnboundedReceiver};

use super::{AppModel, Message};

/// How long a helper gets to close before it's killed.
const CLOSE_WAIT: std::time::Duration = std::time::Duration::from_secs(2);
/// The dialog's page: how wide the message is laid out, in CSS pixels (mail
/// is made for about 600 to 700), and drawn at twice that, so it's sharp on
/// a HiDPI screen.
pub const PAGE_WIDTH: u32 = 800;
const PAGE_SCALE: f32 = 2.0;
/// The tallest piece the page is cut into, in device pixels: a GPU texture
/// has a size limit (often 8192), and a long newsletter at 2x is past it.
const STRIP: u32 = 2048;

#[derive(Debug, Clone)]
pub enum OriginalMsg {
    /// A card's Show original.
    Show(String),
    /// `O`: the active message's, else the newest.
    ShowActive,
    /// Load remote content: the dialog's, a card's while a window is open,
    /// or `L`.
    LoadRemote,
    /// The dialog's Open in a window.
    OpenWindow,
    /// The dialog's Close, or Esc.
    Close,
    /// A link in the dialog's list.
    OpenLink(String),
    /// What a showing sends back, with its number.
    Update(u64, Update),
}

#[derive(Debug, Clone)]
pub enum Update {
    /// Fetched and handed to the helper: the message's links.
    Shown {
        links: Vec<OriginalLink>,
    },
    /// The dialog's snapshot, in strips.
    Page(Page),
    /// A link followed in the window.
    Link(String),
    /// The window was closed.
    Closed,
    /// No HTML, or it can't be shown (why).
    NoOriginal(String),
    Failed(String),
}

/// The snapshot, cut into strips top to bottom, each no taller than
/// `STRIP`.
#[derive(Debug, Clone)]
pub struct Page {
    pub strips: Vec<image::Handle>,
}

/// Where the original is shown.
pub enum Place {
    /// The dialog: the page once its snapshot comes, and the links.
    Dialog {
        page: Option<Page>,
        links: Vec<OriginalLink>,
    },
    /// The helper's window.
    Window,
}

/// What's showing now. Dropping it ends the showing: the helper is asked to
/// close.
pub struct Showing {
    session: u64,
    pub email_id: String,
    pub subject: String,
    pub remote: RemoteContent,
    pub place: Place,
    commands: mpsc::UnboundedSender<ToHelper>,
}

impl Showing {
    pub fn in_dialog(&self) -> bool {
        matches!(self.place, Place::Dialog { .. })
    }
}

/// Which way to show it.
#[derive(Debug, Clone, Copy)]
enum Way {
    Dialog,
    Window,
}

impl AppModel {
    pub(super) fn handle_original(&mut self, msg: OriginalMsg) -> Task<Message> {
        match msg {
            OriginalMsg::Show(email_id) => {
                self.show_original(email_id, Way::Dialog, RemoteContent::Blocked)
            }
            OriginalMsg::ShowActive => {
                let active = self
                    .active_conversation_id
                    .clone()
                    .or_else(|| self.conversation.last().map(|e| e.email_id.clone()));
                let Some(email_id) = active else {
                    self.status_message = "Open a conversation to show its original".into();
                    return Task::none();
                };
                self.show_original(email_id, Way::Dialog, RemoteContent::Blocked)
            }
            OriginalMsg::LoadRemote => {
                let Some(showing) = self.original.as_mut() else {
                    return Task::none();
                };
                if showing.remote == RemoteContent::Allowed {
                    return Task::none();
                }
                showing.remote = RemoteContent::Allowed;
                // A closed channel means the showing ended; its update says why.
                let _ = showing.commands.send(ToHelper::Remote {
                    remote: RemoteContent::Allowed,
                });
                self.status_message =
                    "Remote content loaded: the sender can see that and when you read it".into();
                Task::none()
            }
            OriginalMsg::OpenWindow => {
                let Some(showing) = self.original.as_ref().filter(|s| s.in_dialog()) else {
                    return Task::none();
                };
                let (email_id, remote) = (showing.email_id.clone(), showing.remote);
                self.show_original(email_id, Way::Window, remote)
            }
            OriginalMsg::Close => {
                self.original = None;
                Task::none()
            }
            OriginalMsg::OpenLink(url) => {
                self.status_message = match open_link(&url) {
                    Ok(()) => format!("Opened {url}"),
                    Err(refused) => refused.to_string(),
                };
                Task::none()
            }
            OriginalMsg::Update(session, update) => {
                self.apply_original(session, update);
                Task::none()
            }
        }
    }

    fn apply_original(&mut self, session: u64, update: Update) {
        let Some(showing) = self.original.as_mut().filter(|s| s.session == session) else {
            return;
        };
        match update {
            Update::Shown { links } => match &mut showing.place {
                Place::Dialog { links: shown, .. } => *shown = links,
                // What's enforced: Open in a window carries remote content
                // on from the dialog (#255).
                Place::Window => {
                    self.status_message = match showing.remote {
                        RemoteContent::Blocked => {
                            "The original is in its window; remote content is blocked"
                        }
                        RemoteContent::Allowed => {
                            "The original is in its window, remote content loaded: the sender can see that and when you read it"
                        }
                    }
                    .into();
                }
            },
            Update::Page(page) => {
                if let Place::Dialog { page: shown, .. } = &mut showing.place {
                    *shown = Some(page);
                }
            }
            Update::Link(url) => {
                self.status_message = match open_link(&url) {
                    Ok(()) => format!("Opened {url}"),
                    Err(refused) => refused.to_string(),
                };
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
    }

    fn show_original(
        &mut self,
        email_id: String,
        way: Way,
        remote: RemoteContent,
    ) -> Task<Message> {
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
        let subject = if summary.subject.is_empty() {
            "(no subject)".to_string()
        } else {
            summary.subject.clone()
        };
        self.original_sessions += 1;
        let session = self.original_sessions;
        let (commands, commands_rx) = mpsc::unbounded_channel();
        let place = match way {
            Way::Dialog => Place::Dialog {
                page: None,
                links: Vec::new(),
            },
            Way::Window => Place::Window,
        };
        // Replacing an earlier one drops its sender, which closes it.
        self.original = Some(Showing {
            session,
            email_id: email_id.clone(),
            subject: subject.clone(),
            remote,
            place,
            commands,
        });
        self.status_message = String::new();
        let start = Start {
            client,
            email_id,
            helper,
            title: subject,
            way,
            remote,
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
    way: Way,
    remote: RemoteContent,
}

/// One showing: fetch the original, start the helper, show it, then pass the
/// app's requests in and the helper's events out until it ends or the app
/// drops its `Showing`.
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
    let (mode, name, cant) = match start.way {
        Way::Dialog => (
            Mode::Snapshot {
                width: PAGE_WIDTH,
                scale: PAGE_SCALE,
            },
            ModeName::Snapshot,
            "the HTML view helper can't render a snapshot here",
        ),
        Way::Window => (
            Mode::Window { title: start.title },
            ModeName::Window,
            "the HTML view helper can't open a window here (it needs a Wayland session)",
        ),
    };
    if !helper.offers(name) {
        let _ = output.send(Update::Failed(cant.into())).await;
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
        remote: start.remote,
        mode,
    });
    if let Err(e) = requests.send(&show).await {
        let _ = output
            .send(Update::Failed(format!("the HTML view helper: {e}")))
            .await;
        return;
    }
    let _ = output
        .send(Update::Shown {
            links: original.links,
        })
        .await;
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
                // None: the app dropped the showing.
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
                    Ok(Some(FromHelper::Snapshot { png, .. })) => (strips(png).await, Ended::No),
                    Ok(Some(FromHelper::Link { url })) => (Update::Link(url), Ended::No),
                    Ok(Some(FromHelper::Closed)) => (Update::Closed, Ended::Yes),
                    Ok(Some(FromHelper::Error { message })) => (Update::Failed(message), Ended::Yes),
                    Ok(Some(FromHelper::Hello { .. })) => continue,
                    Ok(None) => (Update::Failed("the HTML view helper stopped".into()), Ended::Yes),
                    Err(e) => (Update::Failed(format!("the HTML view helper: {e}")), Ended::Yes),
                };
                let ended = if matches!(update, Update::Failed(_)) { Ended::Yes } else { ended };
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

/// The snapshot decoded and cut into strips, off the main loop: a long page
/// is a big image.
async fn strips(png: Vec<u8>) -> Update {
    match tokio::task::spawn_blocking(move || cut(&png)).await {
        Ok(Ok(page)) => Update::Page(page),
        Ok(Err(e)) => Update::Failed(format!("the snapshot: {e}")),
        Err(e) => Update::Failed(format!("the snapshot: {e}")),
    }
}

/// A PNG cut into strips of `STRIP` rows (the last one shorter), each as
/// wide as the page.
fn cut(png: &[u8]) -> Result<Page, ::image::ImageError> {
    let page = ::image::load_from_memory_with_format(png, ::image::ImageFormat::Png)?.into_rgba8();
    let width = page.width();
    // A strip is whole rows, so it's a run of the page's bytes: 4 a pixel.
    let row = width as usize * 4;
    let strips = page
        .as_raw()
        .chunks(row * STRIP as usize)
        .map(|rows| {
            let tall = u32::try_from(rows.len() / row).unwrap_or(STRIP);
            image::Handle::from_rgba(width, tall, rows.to_vec())
        })
        .collect();
    Ok(Page { strips })
}

/// Whether an event ends the showing.
#[derive(PartialEq, Eq)]
enum Ended {
    Yes,
    No,
}

#[cfg(test)]
#[path = "original_tests.rs"]
mod tests;
