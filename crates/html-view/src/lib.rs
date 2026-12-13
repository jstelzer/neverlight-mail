//! # html-view
//!
//! A message's original HTML (#35), shown by a helper program that runs the
//! platform's own web engine: WPE WebKit on Linux, `WKWebView` on macOS
//! (#36). The clients never link an engine: they find the helper
//! ([`locate`]), start it ([`Helper::start`]) and talk to it over its stdin
//! and stdout in the protocol in `PROTOCOL.md` ([`protocol`]).
//!
//! The helper shows the message in its own window, or renders it to a PNG
//! for a terminal that can draw images. It never fetches the message or
//! holds a credential: the client hands it HTML already prepared by core and
//! the inline parts it names, and gets back snapshots and followed links.
//!
//! This crate makes no network requests and has no engine, UI or other
//! workspace crate in its dependency tree (`deny.toml`).

mod connection;
mod error;
mod helper;
pub mod protocol;

pub use connection::{Connection, Events, MAX_LINE, Requests};
pub use error::HelperError;
pub use helper::{HELPER, Helper, HelperRequests, locate, locate_in, search_path};
pub use protocol::PROTOCOL;
