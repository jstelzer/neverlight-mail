//! Which terminal this is, asked of the terminal itself (XTVERSION), not
//! read from the environment: over ssh, `TERM_PROGRAM` and
//! `WEZTERM_EXECUTABLE` don't arrive. ratatui-image recognizes WezTerm only
//! by `WEZTERM_EXECUTABLE`, so over ssh it picked kitty images for it, whose
//! unicode placeholders WezTerm doesn't draw: rows of missing glyphs.

use std::io::{self, Read, Write};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use ratatui_image::picker::ProtocolType;

/// How long the terminal gets to answer.
const WAIT: Duration = Duration::from_secs(1);
/// XTVERSION, then a status report: every terminal answers the second, so
/// the read ends whether or not it knows the first.
const QUERY: &[u8] = b"\x1b[>0q\x1b[5n";
const STATUS_OK: &[u8] = b"\x1b[0n";

/// The terminal's name and version, as it says (`WezTerm 20240203-...`), or
/// `None` if it doesn't say. Call in raw mode, before anything else reads
/// stdin.
pub fn identify() -> Option<String> {
    let mut out = io::stdout();
    out.write_all(QUERY).ok()?;
    out.flush().ok()?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut seen = Vec::new();
        let mut buf = [0u8; 256];
        let mut stdin = io::stdin();
        while !seen.windows(STATUS_OK.len()).any(|w| w == STATUS_OK) && seen.len() < 4096 {
            match stdin.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => seen.extend_from_slice(&buf[..n]),
            }
        }
        let _ = tx.send(seen);
    });
    let reply = rx.recv_timeout(WAIT).ok()?;
    xtversion(&reply)
}

/// The text of an XTVERSION reply (`DCS > | text ST`) in `reply`.
fn xtversion(reply: &[u8]) -> Option<String> {
    const START: &[u8] = b"\x1bP>|";
    let at = reply.windows(START.len()).position(|w| w == START)? + START.len();
    let rest = &reply[at..];
    let end = rest
        .windows(2)
        .position(|w| w == b"\x1b\\")
        .or_else(|| rest.iter().position(|&b| b == 0x9c || b == 0x07))?;
    let text = String::from_utf8_lossy(&rest[..end]).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// What to use instead of the picker's choice in a terminal known to draw
/// it wrong: WezTerm and Konsole don't implement kitty's placeholders, and
/// Konsole's sixel is unreliable; WezTerm draws iTerm2 images. The same
/// choices ratatui-image makes when the environment names them.
pub fn image_protocol(terminal: &str) -> Option<ProtocolType> {
    let name = terminal.to_ascii_lowercase();
    if name.starts_with("wezterm") {
        Some(ProtocolType::Iterm2)
    } else if name.starts_with("konsole") {
        Some(ProtocolType::Halfblocks)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reply_names_the_terminal() {
        let reply = b"\x1bP>|WezTerm 20240203-110809-5046fc22\x1b\\\x1b[0n";
        assert_eq!(
            xtversion(reply).as_deref(),
            Some("WezTerm 20240203-110809-5046fc22")
        );
        assert_eq!(
            xtversion(b"\x1bP>|kitty(0.39.1)\x1b\\\x1b[0n").as_deref(),
            Some("kitty(0.39.1)")
        );
        // Other replies first; an 8-bit ST.
        assert_eq!(
            xtversion(b"\x1b[?62;4c\x1bP>|foot(1.20.0)\x9c").as_deref(),
            Some("foot(1.20.0)")
        );
    }

    #[test]
    fn no_reply_names_nothing() {
        assert_eq!(xtversion(b"\x1b[0n"), None);
        assert_eq!(xtversion(b"\x1bP>|\x1b\\"), None);
        assert_eq!(xtversion(b"\x1bP>|unterminated"), None);
    }

    #[test]
    fn wezterm_gets_iterm2_and_konsole_no_images() {
        assert_eq!(
            image_protocol("WezTerm 20240203-110809-5046fc22"),
            Some(ProtocolType::Iterm2)
        );
        assert_eq!(
            image_protocol("Konsole 24.02.1"),
            Some(ProtocolType::Halfblocks)
        );
        assert_eq!(image_protocol("kitty(0.39.1)"), None);
        assert_eq!(image_protocol("ghostty 1.1.3"), None);
    }
}
