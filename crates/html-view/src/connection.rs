//! Talking to a helper over any pair of streams: a child's stdio, or a
//! test's in-memory pipe.

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::error::HelperError;
use crate::protocol::{FromHelper, ModeName, PROTOCOL, ToHelper};

/// The longest line read from a helper: a snapshot of a long page at a high
/// scale, in base64. A longer one is refused rather than buffered.
pub const MAX_LINE: u64 = 128 * 1024 * 1024;

/// A helper that said hello in this crate's protocol.
#[derive(Debug)]
pub struct Connection<R, W> {
    requests: Requests<W>,
    events: Events<R>,
}

/// The sending half: requests to the helper.
#[derive(Debug)]
pub struct Requests<W> {
    writer: W,
    modes: Vec<ModeName>,
}

/// The receiving half: the helper's events. Read it from one task, not as a
/// `select!` branch that may be cancelled: a cancelled read loses the part
/// of a line it had.
#[derive(Debug)]
pub struct Events<R> {
    reader: R,
    max_line: u64,
}

impl<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin> Connection<R, W> {
    /// Wait for the helper's hello and check its protocol version.
    pub async fn open(mut reader: R, writer: W) -> Result<Self, HelperError> {
        let first = read_message(&mut reader, MAX_LINE)
            .await?
            .ok_or(HelperError::Ended)?;
        let FromHelper::Hello { protocol, modes } = first else {
            return Err(HelperError::NoHello(first));
        };
        if protocol != PROTOCOL {
            return Err(HelperError::Version(protocol));
        }
        Ok(Self {
            requests: Requests { writer, modes },
            events: Events {
                reader,
                max_line: MAX_LINE,
            },
        })
    }

    /// Refuse lines longer than `max_line` bytes instead of [`MAX_LINE`].
    pub fn with_max_line(mut self, max_line: u64) -> Self {
        self.events.max_line = max_line;
        self
    }

    /// The modes the helper can show here.
    pub fn modes(&self) -> &[ModeName] {
        self.requests.modes()
    }

    pub fn offers(&self, mode: ModeName) -> bool {
        self.requests.offers(mode)
    }

    pub async fn send(&mut self, message: &ToHelper) -> Result<(), HelperError> {
        self.requests.send(message).await
    }

    /// The helper's next message; `None` once it has closed its output.
    pub async fn recv(&mut self) -> Result<Option<FromHelper>, HelperError> {
        self.events.recv().await
    }

    /// The two halves, to send from one task and read in another.
    pub fn split(self) -> (Requests<W>, Events<R>) {
        (self.requests, self.events)
    }
}

impl<W: AsyncWrite + Unpin> Requests<W> {
    pub fn modes(&self) -> &[ModeName] {
        &self.modes
    }

    pub fn offers(&self, mode: ModeName) -> bool {
        self.modes.contains(&mode)
    }

    /// Send one message. A `Show` in a mode the helper didn't offer is
    /// refused here, unsent.
    pub async fn send(&mut self, message: &ToHelper) -> Result<(), HelperError> {
        if let ToHelper::Show(show) = message {
            let mode = show.mode.name();
            if !self.offers(mode) {
                return Err(HelperError::NotOffered(mode));
            }
        }
        let mut line =
            serde_json::to_vec(message).map_err(|e| HelperError::Malformed(e.to_string()))?;
        line.push(b'\n');
        self.writer.write_all(&line).await?;
        self.writer.flush().await?;
        Ok(())
    }
}

impl<R: AsyncBufRead + Unpin> Events<R> {
    /// The helper's next message; `None` once it has closed its output.
    pub async fn recv(&mut self) -> Result<Option<FromHelper>, HelperError> {
        read_message(&mut self.reader, self.max_line).await
    }
}

/// One line, parsed. Blank lines are skipped.
async fn read_message<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    max_line: u64,
) -> Result<Option<FromHelper>, HelperError> {
    loop {
        let mut line = Vec::new();
        let read = reader
            .take(max_line + 1)
            .read_until(b'\n', &mut line)
            .await?;
        if read == 0 {
            return Ok(None);
        }
        if line.len() as u64 > max_line {
            return Err(HelperError::TooLong);
        }
        let text = line.trim_ascii();
        if text.is_empty() {
            continue;
        }
        return serde_json::from_slice(text)
            .map(Some)
            .map_err(|e| HelperError::Malformed(e.to_string()));
    }
}

#[cfg(test)]
#[path = "connection_tests.rs"]
mod tests;
