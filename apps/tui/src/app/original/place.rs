//! Where the original can be shown, and how big: decisions with no I/O,
//! tested without a terminal or a helper.

use neverlight_mail_core::config::OriginalPlace;
use ratatui_image::picker::ProtocolType;

/// The operating system, for what counts as a desktop session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    Mac,
    Other,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Other
        }
    }
}

/// Whether a window opened here would be seen by the person at this
/// terminal: on Linux, a Wayland session (WPE, the helper's engine, has no
/// X11 platform); on macOS, a local login,
/// not ssh (a helper started over ssh draws on the Mac's own screen, if
/// anyone's). The helper says too, in its hello: none without a GUI session.
pub fn desktop_session(os: Os, env: impl Fn(&str) -> Option<String>) -> bool {
    let set = |name: &str| env(name).is_some_and(|v| !v.is_empty());
    match os {
        Os::Linux => set("WAYLAND_DISPLAY"),
        Os::Mac => !set("SSH_CONNECTION") && !set("SSH_TTY"),
        Os::Other => false,
    }
}

/// Whether the terminal shows real images. Halfblocks can't show a page
/// of text legibly, so it gets no inline original.
pub fn shows_images(protocol: Option<ProtocolType>) -> bool {
    matches!(
        protocol,
        Some(ProtocolType::Kitty | ProtocolType::Iterm2 | ProtocolType::Sixel)
    )
}

/// What the person asked for: `O` (the preferred place), `W` or `I`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    Preferred,
    Only(OriginalPlace),
}

/// Why a place can't be used here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    NoDesktop,
    NoImages,
}

impl Unavailable {
    pub fn reason(self) -> &'static str {
        match self {
            Self::NoDesktop => "no desktop session here for a window",
            Self::NoImages => "this terminal doesn't show images (kitty, iTerm2 or sixel)",
        }
    }
}

/// What this terminal offers, before the helper is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offered {
    pub window: Result<(), Unavailable>,
    pub inline: Result<(), Unavailable>,
}

impl Offered {
    pub fn here(protocol: Option<ProtocolType>) -> Self {
        let os = Os::current();
        Self {
            window: desktop_session(os, |name| std::env::var(name).ok())
                .then_some(())
                .ok_or(Unavailable::NoDesktop),
            inline: shows_images(protocol)
                .then_some(())
                .ok_or(Unavailable::NoImages),
        }
    }

    fn get(self, place: OriginalPlace) -> Result<(), Unavailable> {
        match place {
            OriginalPlace::Window => self.window,
            OriginalPlace::Inline => self.inline,
        }
    }

    /// The place to use: the one asked for, or for `Preferred` the
    /// preferred one, else the other. The error is the asked-for (or
    /// preferred) place's reason.
    pub fn choose(
        self,
        wanted: Wanted,
        prefer: OriginalPlace,
    ) -> Result<OriginalPlace, Unavailable> {
        match wanted {
            Wanted::Only(place) => self.get(place).map(|()| place),
            Wanted::Preferred => {
                let other = match prefer {
                    OriginalPlace::Window => OriginalPlace::Inline,
                    OriginalPlace::Inline => OriginalPlace::Window,
                };
                match (self.get(prefer), self.get(other)) {
                    (Ok(()), _) => Ok(prefer),
                    (Err(_), Ok(())) => Ok(other),
                    (Err(why), Err(_)) => Err(why),
                }
            }
        }
    }
}

/// CSS pixels the page is laid out in, at most: past this a pane draws the
/// page larger rather than wider, as a browser zooms.
const WIDEST_CSS: f32 = 800.0;
/// The most device pixels per CSS pixel.
const MOST_SCALE: f32 = 2.0;

/// The snapshot for a pane `pane_px` device pixels wide: its width in CSS
/// pixels and its scale, so that `width * scale` fills the pane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snap {
    pub width: u32,
    pub scale: f32,
}

impl Snap {
    pub fn for_pane(pane_px: u32) -> Self {
        let scale = (pane_px as f32 / WIDEST_CSS).clamp(1.0, MOST_SCALE);
        Self {
            width: Self::css(pane_px, scale),
            scale,
        }
    }

    /// The same scale for a pane resized to `pane_px`.
    pub fn resized(self, pane_px: u32) -> Self {
        Self {
            width: Self::css(pane_px, self.scale),
            ..self
        }
    }

    fn css(pane_px: u32, scale: f32) -> u32 {
        ((pane_px as f32 / scale).floor() as u32).max(1)
    }
}

/// The rows of a page `page_px` tall shown in a view `view_px` tall,
/// scrolled down `scroll_px`: (top, height), never past the page's end.
pub fn crop(page_px: u32, view_px: u32, scroll_px: u32) -> (u32, u32) {
    let height = view_px.min(page_px);
    let top = scroll_px.min(page_px - height);
    (top, height)
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
