//! The message's original HTML (#36), through the HTML view helper
//! (`crates/html-view`): `O` shows the open conversation's newest message
//! the preferred way, `W` in a window, `I` inline (an image in the reading
//! pane, for kitty, iTerm2 / WezTerm and sixel terminals); `P` switches the
//! preferred way (core `ViewConfig`). place.rs decides what this terminal
//! offers; session.rs runs one showing. Inline: ↑↓ / j k scroll, PgUp PgDn,
//! a link's number then Enter opens it, `L` loads remote content, Esc
//! closes. While a window is open, `L` loads remote content in it.
//! A trusted sender's newest message is shown inline by itself (#215,
//! `trusted.rs`), when core's decision on the fetched original allows.

use crossterm::event::{KeyCode, KeyEvent};
use image::DynamicImage;
use neverlight_mail_core::config::OriginalPlace;
use neverlight_mail_core::email::OriginalLink;
use neverlight_mail_core::trust::TrustedSender;
use neverlight_mail_html_view::protocol::{RemoteContent, ToHelper};
use ratatui::layout::Rect;
use ratatui_image::Resize;
use ratatui_image::protocol::Protocol;
use tokio::sync::mpsc;

use super::navigation::Step;
use super::{App, AppEvent};

mod place;
mod session;

pub use place::Wanted;
pub use session::{OriginalUpdate, Update};
#[cfg(test)]
pub(super) use tests::view_for;

use place::{Offered, Snap, crop};

/// The page shown inline: the whole snapshot, and the protocol for the part
/// of it last drawn (kept until the scroll or the area changes).
pub struct Page {
    image: DynamicImage,
    drawn: Option<(Rect, u32, Protocol)>,
}

pub enum Showing {
    Loading,
    /// In a window the helper owns.
    Window,
    Inline(Page),
}

/// Why an original is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// `O`, `W` or `I`.
    Asked,
    /// By itself, for a trusted sender (#215).
    Trusted,
}

pub struct OriginalView {
    session: u64,
    pub email_id: String,
    pub origin: Origin,
    pub place: OriginalPlace,
    pub subject: String,
    pub remote: RemoteContent,
    pub showing: Showing,
    pub links: Vec<OriginalLink>,
    /// The link number typed so far.
    pub typed: String,
    /// Lines scrolled down, inline.
    pub scroll: u16,
    /// Lines the image area had when last drawn.
    view_lines: u16,
    snap: Snap,
    /// The pane width in device pixels the last snapshot was asked for.
    asked_px: u32,
    commands: mpsc::UnboundedSender<ToHelper>,
}

impl OriginalView {
    fn send(&self, message: ToHelper) {
        // A closed channel means the session ended; its update says why.
        let _ = self.commands.send(message);
    }

    /// The pane's longest scroll, in lines.
    fn last_line(&self, font_height: u16) -> u16 {
        let Showing::Inline(page) = &self.showing else {
            return 0;
        };
        let page_lines = page.image.height().div_ceil(u32::from(font_height.max(1)));
        u16::try_from(page_lines)
            .unwrap_or(u16::MAX)
            .saturating_sub(self.view_lines)
    }
}

impl App {
    fn font_size(&self) -> (u16, u16) {
        self.picker.as_ref().map_or((8, 16), |p| p.font_size())
    }

    /// The reading pane's inside width in device pixels, from the last frame.
    fn pane_px(&self) -> u32 {
        u32::from(self.layout_rects.body.width.saturating_sub(2)) * u32::from(self.font_size().0)
    }

    pub(super) fn show_original(&mut self, wanted: Wanted) {
        self.start_original(wanted, None);
    }

    /// Start showing the open conversation's newest message: as asked, or,
    /// with `trusted` (its account's list), for a trusted sender.
    pub(super) fn start_original(&mut self, wanted: Wanted, trusted: Option<Vec<TrustedSender>>) {
        let Some(email) = self.conversation.last() else {
            self.status = "Open a conversation to show its original".into();
            return;
        };
        let summary = email.summary.clone();
        let place = match Offered::here(self.picker_protocol).choose(wanted, self.view.original) {
            Ok(place) => place,
            Err(why) => {
                self.status = format!("Can't show the original: {}", why.reason());
                return;
            }
        };
        let Some(helper) = neverlight_mail_html_view::locate() else {
            self.status = format!(
                "Can't show the original: no {} (the HTML view helper) installed",
                neverlight_mail_html_view::HELPER
            );
            return;
        };
        let Some(client) = self
            .account_idx_by_id(&summary.account_id)
            .and_then(|i| self.accounts[i].client.clone())
        else {
            self.status = "No connection — waiting for reconnect…".into();
            return;
        };
        self.original_sessions += 1;
        let session = self.original_sessions;
        let asked_px = self.pane_px();
        let snap = Snap::for_pane(asked_px);
        let (commands, commands_rx) = mpsc::unbounded_channel();
        let origin = match trusted {
            Some(_) => Origin::Trusted,
            None => Origin::Asked,
        };
        let title = if summary.subject.is_empty() {
            "(no subject)".to_string()
        } else {
            summary.subject.clone()
        };
        session::spawn(
            session::Start {
                session,
                client,
                email_id: summary.email_id.clone(),
                helper,
                place,
                title: title.clone(),
                snap,
                remote: RemoteContent::Blocked,
                trusted,
            },
            commands_rx,
            self.bg_tx.clone(),
        );
        // Replacing an earlier one drops its sender, which closes it.
        self.original = Some(OriginalView {
            session,
            email_id: summary.email_id.clone(),
            origin,
            place,
            subject: title,
            remote: RemoteContent::Blocked,
            showing: Showing::Loading,
            links: Vec::new(),
            typed: String::new(),
            scroll: 0,
            view_lines: 0,
            snap,
            asked_px,
            commands,
        });
        self.status = "Loading the original…".into();
    }

    /// Whether this terminal shows the original inline.
    pub(super) fn inline_offered(&self) -> bool {
        Offered::here(self.picker_protocol)
            .choose(Wanted::Only(OriginalPlace::Inline), self.view.original)
            .is_ok()
    }

    pub(super) fn close_original(&mut self) {
        self.original = None;
    }

    /// `P`: switch which way `O` shows the original, and save it.
    pub(super) fn switch_original_place(&mut self) {
        self.view.original = match self.view.original {
            OriginalPlace::Window => OriginalPlace::Inline,
            OriginalPlace::Inline => OriginalPlace::Window,
        };
        let way = match self.view.original {
            OriginalPlace::Window => "in a window",
            OriginalPlace::Inline => "inline",
        };
        self.status = match self.view.save() {
            Ok(()) => format!("O now shows the original {way}"),
            Err(e) => format!("O shows the original {way} (not saved: {e})"),
        };
    }

    /// `L`: load remote content in the original shown. The helper shows it
    /// again with it.
    pub(super) fn load_original_remote(&mut self) {
        let Some(view) = &mut self.original else {
            return;
        };
        if view.remote == RemoteContent::Allowed {
            return;
        }
        view.remote = RemoteContent::Allowed;
        view.send(ToHelper::Remote {
            remote: RemoteContent::Allowed,
        });
        self.status = "Remote content loaded: the sender can see that and when you read it".into();
    }

    pub(super) fn apply_original(&mut self, update: OriginalUpdate) {
        let Some(view) = self
            .original
            .as_mut()
            .filter(|v| v.session == update.session)
        else {
            return;
        };
        match update.update {
            Update::Shown { links, remote } => {
                view.links = links;
                // Allowed at a trusted sender's level; never lowers an `L`.
                if remote == RemoteContent::Allowed {
                    view.remote = remote;
                }
                if view.place == OriginalPlace::Window {
                    view.showing = Showing::Window;
                    // What's enforced, even if L came while it loaded (#255).
                    self.status = match view.remote {
                        RemoteContent::Blocked => {
                            "The original is in its window: L loads remote content"
                        }
                        RemoteContent::Allowed => {
                            "The original is in its window, remote content loaded: the sender can see that and when you read it"
                        }
                    }
                    .into();
                }
            }
            Update::Page(image) => {
                view.showing = Showing::Inline(Page { image, drawn: None });
                let (_, font_height) = self.font_size();
                let Some(view) = self.original.as_mut() else {
                    return;
                };
                view.scroll = view.scroll.min(view.last_line(font_height));
                self.status = String::new();
            }
            Update::Link(url) => self.status = self.follow_link(&url),
            Update::Closed => self.close_original(),
            Update::NotTrusted(why) => {
                self.close_original();
                if let Some(why) = why {
                    self.status = why;
                }
            }
            Update::NoOriginal(why) => {
                self.close_original();
                self.status = format!("No original to show: {why}");
            }
            Update::Failed(why) => {
                self.close_original();
                self.status = format!("The original: {why}");
            }
        }
    }

    /// Keys while the original is shown inline. `None`: not shown inline,
    /// so the key is the app's.
    pub(super) fn handle_original_key(&mut self, key: KeyEvent) -> Option<AppEvent> {
        let (_, font_height) = self.font_size();
        let view = self.original.as_mut()?;
        if view.place != OriginalPlace::Inline {
            return None;
        }
        let page = view.view_lines.max(2) - 1;
        let last = view.last_line(font_height);
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.close_original(),
            KeyCode::Down | KeyCode::Char('j') => {
                view.scroll = view.scroll.saturating_add(1).min(last)
            }
            KeyCode::Up | KeyCode::Char('k') => view.scroll = view.scroll.saturating_sub(1),
            KeyCode::PageDown | KeyCode::Char(' ') => {
                view.scroll = view.scroll.saturating_add(page).min(last);
            }
            KeyCode::PageUp | KeyCode::Char('b') => view.scroll = view.scroll.saturating_sub(page),
            KeyCode::Home | KeyCode::Char('g') => view.scroll = 0,
            KeyCode::End | KeyCode::Char('G') => view.scroll = last,
            KeyCode::Char('L') => self.load_original_remote(),
            KeyCode::Char(d @ '0'..='9') => view.typed.push(d),
            KeyCode::Backspace => {
                view.typed.pop();
            }
            KeyCode::Enter => {
                let typed = std::mem::take(&mut view.typed);
                let chosen = typed
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|i| view.links.get(i));
                let chosen = chosen.map(|link| link.url.clone());
                self.status = match chosen {
                    // Mail opens compose here (#330).
                    Some(url) => self.follow_link(&url),
                    None => format!("No link {typed}"),
                };
            }
            _ => {}
        }
        Some(AppEvent::Continue)
    }

    /// The mouse wheel over the reading pane: scroll the inline original,
    /// if one is shown.
    pub(super) fn scroll_original(&mut self, step: Step, lines: u16) -> bool {
        let (_, font_height) = self.font_size();
        let Some(view) = self
            .original
            .as_mut()
            .filter(|v| v.place == OriginalPlace::Inline)
        else {
            return false;
        };
        let last = view.last_line(font_height);
        view.scroll = match step {
            Step::Up => view.scroll.saturating_sub(lines),
            Step::Down => view.scroll.saturating_add(lines).min(last),
        };
        true
    }

    /// The protocol drawing the inline page in `area`, at the current
    /// scroll; made again only when either changed. Asks the helper for a
    /// new snapshot when the pane's width did.
    pub fn original_page(&mut self, area: Rect) -> Option<&Protocol> {
        let (font_width, font_height) = self.font_size();
        let picker = self.picker.as_ref()?;
        let view = self.original.as_mut()?;
        view.view_lines = area.height;
        let pane_px = u32::from(area.width) * u32::from(font_width);
        if pane_px != view.asked_px && pane_px > 0 {
            view.asked_px = pane_px;
            view.snap = view.snap.resized(pane_px);
            view.send(ToHelper::Resize {
                width: view.snap.width,
            });
        }
        let scroll = view.scroll;
        let Showing::Inline(page) = &mut view.showing else {
            return None;
        };
        let fresh = page
            .drawn
            .as_ref()
            .is_some_and(|(at, line, _)| *at == area && *line == u32::from(scroll));
        if !fresh {
            let font_height = u32::from(font_height);
            let (top, height) = crop(
                page.image.height(),
                u32::from(area.height) * font_height,
                u32::from(scroll) * font_height,
            );
            let part = page.image.crop_imm(0, top, page.image.width(), height);
            match picker.new_protocol(part, area, Resize::Fit(None)) {
                Ok(protocol) => page.drawn = Some((area, u32::from(scroll), protocol)),
                Err(e) => {
                    log::warn!("original page: {e}");
                    page.drawn = None;
                }
            }
        }
        page.drawn.as_ref().map(|(_, _, protocol)| protocol)
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
