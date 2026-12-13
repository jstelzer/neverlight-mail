use std::fmt;

use crate::protocol::{FromHelper, ModeName};

/// Why a helper can't be used, or stopped being usable.
#[derive(Debug)]
pub enum HelperError {
    /// Starting it, or reading or writing its pipes, failed.
    Io(std::io::Error),
    /// It ended its output before saying hello.
    Ended,
    /// Its first message wasn't a hello.
    NoHello(FromHelper),
    /// It speaks another protocol version.
    Version(u32),
    /// A line that isn't a message.
    Malformed(String),
    /// A line longer than [`crate::MAX_LINE`]; the rest of it is unread, so
    /// the connection is done.
    TooLong,
    /// A `Show` in a mode the helper didn't offer; nothing was sent.
    NotOffered(ModeName),
}

impl fmt::Display for HelperError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HelperError::Io(e) => write!(f, "the HTML view helper: {e}"),
            HelperError::Ended => write!(f, "the HTML view helper exited before saying hello"),
            HelperError::NoHello(m) => {
                write!(f, "the HTML view helper began with {m:?}, not a hello")
            }
            HelperError::Version(v) => write!(
                f,
                "the HTML view helper speaks protocol {v}; this build speaks {}",
                crate::PROTOCOL
            ),
            HelperError::Malformed(e) => write!(
                f,
                "the HTML view helper sent a line that isn't a message: {e}"
            ),
            HelperError::TooLong => write!(
                f,
                "the HTML view helper sent a line over {} bytes",
                crate::MAX_LINE
            ),
            HelperError::NotOffered(m) => write!(f, "the HTML view helper can't show {m:?} here"),
        }
    }
}

impl std::error::Error for HelperError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            HelperError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for HelperError {
    fn from(e: std::io::Error) -> Self {
        HelperError::Io(e)
    }
}
