//! The message's own HTML, made ready for a renderer that shows the
//! original (#35).
//!
//! The renderers block every load with three layers (a content filter, a
//! CSP, a dead proxy; #36, #119), but each layer has a gap of its own. On
//! WebKit, a CSP doesn't cover resource hints: with it alone,
//! `<link rel=preconnect>` connected to the sender's host, and so looked its
//! name up. A lookup is an open receipt. So before any renderer sees the
//! HTML, every `<link>` but a stylesheet is removed: an allowlist, so a
//! `rel` written with entities, or a hint added to HTML later, goes too.
//!
//! The rest is passed through byte for byte (lol_html rewrites only what
//! it's told to), so the original looks as its sender made it.
//!
//! ## `<noscript>`
//!
//! The renderers run with JavaScript off, so they parse a `<noscript>`'s
//! content as markup and show it. lol_html parses it as raw text, the way a
//! browser running scripts does, so a `<link>` inside one would go unseen
//! here and still fire there. Every `<noscript>` is unwrapped (its content
//! kept), and the rewrite repeats until a pass changes nothing: the result
//! then holds no `<noscript>` that lol_html can see, and without one its
//! parse and the renderer's agree.

use lol_html::{RewriteStrSettings, element, rewrite_str};

/// Passes before the HTML must have settled. A `<noscript>`'s content is
/// raw text to lol_html, so each level of nested `<noscript>` takes a pass;
/// real mail settles in two at most. More than this is a message built to
/// nest them, and it's shown safe instead.
const MAX_PASSES: usize = 8;

/// Why a message's original HTML can't be shown. The frontend falls back to
/// the safe view; it never hands over the HTML unprepared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OriginalError {
    /// The rewriter refused the HTML (lol_html's reason).
    Unparsable(String),
    /// Still changing after [`MAX_PASSES`] passes.
    DidNotSettle,
}

impl std::fmt::Display for OriginalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unparsable(why) => write!(f, "the message's HTML can't be read: {why}"),
            Self::DidNotSettle => write!(f, "the message's HTML nests <noscript> too deeply"),
        }
    }
}

impl std::error::Error for OriginalError {}

/// The message's HTML for a renderer: every `<link>` whose `rel` isn't
/// exactly `stylesheet` removed, `<noscript>` unwrapped, the rest as sent.
///
/// ```rust
/// let html = r#"<link rel="preconnect" href="https://t.example"><p>Hi</p>"#;
/// let ready = neverlight_mail_html_safe_md::prepare_original(html).unwrap();
/// assert_eq!(ready, "<p>Hi</p>");
/// ```
pub fn prepare_original(html: &str) -> Result<String, OriginalError> {
    let mut current = rewrite(html)?;
    for _ in 1..MAX_PASSES {
        let next = rewrite(&current)?;
        if next == current {
            return Ok(current);
        }
        current = next;
    }
    Err(OriginalError::DidNotSettle)
}

/// One pass.
fn rewrite(html: &str) -> Result<String, OriginalError> {
    let settings = RewriteStrSettings::new()
        .append_element_content_handler(element!("link", |el| {
            // Its own tags only: an HTML `<link>` is void, so that's all of
            // it; in SVG or MathML, where it isn't, what it wraps stays. Right
            // either way, so nothing hangs on lol_html placing it the way the
            // renderer will.
            if !is_stylesheet(el.get_attribute("rel").as_deref()) {
                el.remove_and_keep_content();
            }
            Ok(())
        }))
        .append_element_content_handler(element!("noscript", |el| {
            el.remove_and_keep_content();
            Ok(())
        }));
    rewrite_str(html, settings).map_err(|e| OriginalError::Unparsable(e.to_string()))
}

/// `rel` is exactly the one token `stylesheet`, in any case. Its raw value:
/// one written with entities isn't decoded, so it doesn't match and the
/// link goes.
fn is_stylesheet(rel: Option<&str>) -> bool {
    let Some(rel) = rel else {
        return false;
    };
    let mut tokens = rel
        .split(|c: char| c.is_ascii_whitespace())
        .filter(|t| !t.is_empty());
    matches!(
        (tokens.next(), tokens.next()),
        (Some(token), None) if token.eq_ignore_ascii_case("stylesheet")
    )
}

#[cfg(test)]
#[path = "original_tests.rs"]
mod tests;
