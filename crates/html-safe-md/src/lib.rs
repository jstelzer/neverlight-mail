//! # html-safe-md
//!
//! Convert untrusted HTML into safe, readable markdown.
//!
//! Built for email but useful anywhere you need to render HTML from an
//! untrusted source without a webview, remote fetches, or JavaScript execution.
//!
//! ## Pipeline
//!
//! ```text
//! untrusted HTML → cap (size, nesting) → prep_block_breaks → ammonia (allowlist) → htmd → post_process → safe string
//! ```
//!
//! The original HTML, for a webview that shows it locked down (#35), goes
//! through [`prepare_original`] first: every `<link>` but a stylesheet
//! removed, the rest as sent.
//!
//! ## Quick Start
//!
//! ```rust
//! // Sanitize HTML to markdown with default email-tuned config
//! let md = neverlight_mail_html_safe_md::sanitize_html("<p>Hello <strong>world</strong></p>");
//! assert!(md.contains("**world**"));
//!
//! // Render an email body (prefers plain text, falls back to sanitized HTML)
//! let md = neverlight_mail_html_safe_md::render_email(
//!     Some("Hey, just following up on our conversation from yesterday.\n\nLet me know."),
//!     Some("<p>HTML version</p>"),
//! );
//! assert!(md.contains("following up"));
//! ```

mod depth;
mod links;
mod original;
mod original_links;
mod pipeline;
mod raw_depth;
mod reflow;
mod urls;

pub use links::is_followable;
pub use original::{OriginalError, prepare_original};
pub use original_links::{OriginalLink, original_links};

use std::collections::HashSet;

use links::unlink_unfollowable;
use reflow::unwrap_hard_wrapped;
use urls::shorten_bare_urls;

use pipeline::{
    clean_html, floor_char_boundary, post_process_md, post_process_plain, prep_block_breaks,
};

/// Max HTML input size before truncation (512 KB), cut at the last whole
/// character at or below it.
const DEFAULT_MAX_HTML_BYTES: usize = 512 * 1024;

/// Max markdown output length in chars.
const DEFAULT_MAX_MD_CHARS: usize = 200_000;

/// In plain-text output, reference-style link definitions with URLs longer
/// than this are dropped: a terminal would print them across several lines.
const MAX_URL_LEN: usize = 200;

/// Tags that produce meaningful markdown. Everything else is stripped.
/// Text content inside stripped tags is preserved — only the tags are removed.
const ALLOWED_TAGS: &[&str] = &[
    // Block content
    "p",
    "br",
    "hr",
    "blockquote",
    "pre",
    // Headings
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    // Inline formatting
    "b",
    "strong",
    "i",
    "em",
    "code",
    "s",
    "del",
    "u",
    "small",
    "sub",
    "sup",
    // Lists
    "ul",
    "ol",
    "li",
    // Links (ammonia sanitizes href — no javascript: URIs)
    "a",
];

/// Configuration for the sanitizer.
#[derive(Debug, Clone)]
pub struct Config {
    /// Max HTML input size in bytes before truncation (at a char boundary).
    pub max_html_bytes: usize,
    /// Max markdown output length in chars.
    pub max_md_chars: usize,
    /// Additional tags to allow beyond the default email set.
    pub extra_tags: HashSet<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_html_bytes: DEFAULT_MAX_HTML_BYTES,
            max_md_chars: DEFAULT_MAX_MD_CHARS,
            extra_tags: HashSet::new(),
        }
    }
}

/// Sanitize untrusted HTML and convert to markdown using the default config.
///
/// Strips all tags except semantic content tags (paragraphs, headings, lists,
/// links, inline formatting). No `<img>`, no `<table>`, no `<style>`, no
/// `<script>`. Text inside stripped tags is preserved.
///
/// # Examples
///
/// ```rust
/// let md = neverlight_mail_html_safe_md::sanitize_html("<p>Click <a href=\"https://example.com\">here</a></p>");
/// assert!(md.contains("[here](https://example.com)"));
/// ```
pub fn sanitize_html(html: &str) -> String {
    sanitize_html_with(html, &Config::default())
}

/// Sanitize untrusted HTML and convert to markdown with a custom config.
pub fn sanitize_html_with(html: &str, config: &Config) -> String {
    let clean = clean_html(&prepare(html, config), config);
    let md = to_markdown(&clean);
    let mut md = unlink_unfollowable(&shorten_bare_urls(&post_process_md(&md)));
    truncate_chars(&mut md, config.max_md_chars);
    md
}

/// The sender's HTML made safe to parse, the same for both renders: cut to
/// the input cap on a char boundary (a byte cut inside a multibyte character
/// would panic, #31), nested no deeper than the parser handles quickly
/// (#131), block breaks marked.
fn prepare(html: &str, config: &Config) -> String {
    let html = &html[..floor_char_boundary(html, config.max_html_bytes)];
    let html = raw_depth::limit_raw_depth(html, raw_depth::MAX_RAW_DEPTH);
    prep_block_breaks(&html)
}

/// Keep the first `max` chars of `s`.
fn truncate_chars(s: &mut String, max: usize) {
    if let Some((cut, _)) = s.char_indices().nth(max) {
        s.truncate(cut);
    }
}

/// Sanitized HTML to markdown with htmd, list markers spaced `* item` like
/// the rest of what we render.
fn to_markdown(clean: &str) -> String {
    let options = htmd::options::Options {
        ul_bullet_spacing: 1,
        ol_number_spacing: 1,
        // A bare <pre> is a code block. Off, its text came out as raw
        // markdown: `<pre>![x](https://…)</pre>` became an image (#31).
        bare_pre_as_code_block: true,
        ..Default::default()
    };
    let converter = htmd::HtmlToMarkdown::builder().options(options).build();
    // htmd fails only on a write error, and it writes to a String.
    converter.convert(clean).unwrap_or_default()
}

/// Render an email body as markdown, preferring plain text when available.
///
/// Strategy:
/// 1. If `text_plain` looks like real content, return it as-is.
/// 2. If `text_plain` is junk (stub/tracker), fall through to HTML.
/// 3. Sanitize `text_html` via the ammonia → htmd pipeline.
/// 4. If only junk plain text exists (no HTML), return it anyway.
///
/// # Examples
///
/// ```rust
/// // Plain text preferred when it's real content
/// let md = neverlight_mail_html_safe_md::render_email(
///     Some("Hey,\n\nThis is a real email with enough content to not be junk.\n\nCheers"),
///     Some("<p>HTML version</p>"),
/// );
/// assert!(md.contains("real email"));
///
/// // Falls back to sanitized HTML when plain is a stub
/// let md = neverlight_mail_html_safe_md::render_email(
///     Some("View online"),
///     Some("<p>The <strong>actual</strong> newsletter content lives here.</p>"),
/// );
/// assert!(md.contains("actual"));
/// ```
pub fn render_email(text_plain: Option<&str>, text_html: Option<&str>) -> String {
    render_email_with(text_plain, text_html, &Config::default())
}

/// Render an email body as markdown with a custom config.
pub fn render_email_with(
    text_plain: Option<&str>,
    text_html: Option<&str>,
    config: &Config,
) -> String {
    if let Some(plain) = text_plain {
        if !is_junk_plain(plain) {
            return unlink_unfollowable(&shorten_bare_urls(&unwrap_hard_wrapped(plain)));
        }
    }

    if let Some(html) = text_html {
        return sanitize_html_with(html, config);
    }

    if let Some(plain) = text_plain {
        return unlink_unfollowable(&shorten_bare_urls(&unwrap_hard_wrapped(plain)));
    }

    "[No displayable content]".to_string()
}

/// Render an email body as plain text (no markdown formatting).
///
/// Picks the part as [`render_email`] does: `text_plain` unless it's a stub
/// ([`is_junk_plain`], such as "view this email in your browser"), then the
/// HTML, then the stub. The cache indexes this text for search (#233), so a
/// stub here would hide the message's contents from it.
/// The HTML is cleaned through ammonia first (same as the markdown path) to
/// strip layout tables, styles, and scripts before converting to text.
pub fn render_email_plain(text_plain: Option<&str>, text_html: Option<&str>) -> String {
    if let Some(plain) = text_plain {
        if !is_junk_plain(plain) {
            return plain.to_string();
        }
    }

    if let Some(html) = text_html {
        // The same caps as the markdown path (#31, #131).
        let config = Config::default();
        let clean = clean_html(&prepare(html, &config), &config);
        // Past about 40 levels of quotes or lists the indent alone fills 80
        // columns; overflow then, rather than fail and show nothing.
        let text = html2text::config::plain()
            .allow_width_overflow()
            .string_from_read(clean.as_bytes(), 80)
            .unwrap_or_default();
        return post_process_plain(&text);
    }

    if let Some(plain) = text_plain {
        return plain.to_string();
    }

    "[No displayable content]".to_string()
}

/// Returns true if the plain-text part looks like a stub or tracking junk
/// rather than real email content.
///
/// Heuristics:
/// - Empty or whitespace-only
/// - Under 40 characters
/// - Two or fewer lines
pub fn is_junk_plain(s: &str) -> bool {
    let t = s.trim();
    t.is_empty() || t.len() < 40 || t.lines().count() <= 2
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
