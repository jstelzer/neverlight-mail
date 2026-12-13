//! The messages between a client and the helper (PROTOCOL.md): one JSON
//! object per line, tagged by `type`, bytes as base64.

use serde::{Deserialize, Serialize};

/// The protocol version this crate speaks. The helper states its own in
/// [`FromHelper::Hello`]; a client refuses any other.
pub const PROTOCOL: u32 = 1;

/// What a client sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToHelper {
    /// Show a message: replaces whatever was shown.
    Show(Show),
    /// Show the same message with remote content allowed or blocked again:
    /// a window reloads, snapshot mode sends a new snapshot.
    Remote { remote: RemoteContent },
    /// Snapshot mode: render again at this width (CSS pixels).
    Resize { width: u32 },
    /// Close the window, if any, and exit.
    Close,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Show {
    /// The message's HTML as core's `get_original` prepared it.
    pub html: String,
    /// The parts its `cid:` references name.
    pub parts: Vec<Part>,
    pub remote: RemoteContent,
    pub mode: Mode,
}

/// A part the HTML shows as `cid:<content_id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    /// Without angle brackets.
    pub content_id: String,
    pub mime_type: String,
    #[serde(with = "base64_bytes")]
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteContent {
    /// Nothing in the message reaches the network.
    Blocked,
    /// The reader's explicit second step: remote content loads.
    Allowed,
}

/// How the helper shows the message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Mode {
    /// Its own window, titled `title`; link clicks and the window closing
    /// come back as events.
    Window { title: String },
    /// No window: the whole page rendered `width` CSS pixels wide, as a PNG
    /// `scale` device pixels per CSS pixel, sent as a [`FromHelper::Snapshot`].
    Snapshot { width: u32, scale: f32 },
}

impl Mode {
    pub fn name(&self) -> ModeName {
        match self {
            Mode::Window { .. } => ModeName::Window,
            Mode::Snapshot { .. } => ModeName::Snapshot,
        }
    }
}

/// A mode without its arguments: what a helper offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeName {
    Window,
    Snapshot,
}

/// What the helper sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromHelper {
    /// First, before anything else: its protocol version and the modes it
    /// can show here (a window needs a desktop session).
    Hello { protocol: u32, modes: Vec<ModeName> },
    /// The page as a PNG, `width` × `height` device pixels.
    Snapshot {
        #[serde(with = "base64_bytes")]
        png: Vec<u8>,
        width: u32,
        height: u32,
    },
    /// The reader followed a link; the helper didn't open it.
    Link { url: String },
    /// The reader closed the window.
    Closed,
    /// A request failed; the helper keeps running.
    Error { message: String },
}

mod base64_bytes {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(bytes))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        // Owned: a JSON string may escape `/` (Swift's JSONEncoder does),
        // and an escaped one can't be borrowed.
        let text = String::deserialize(d)?;
        STANDARD.decode(text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
