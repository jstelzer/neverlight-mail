//! The links a reader can follow from a message (#281): the web and mail.
//!
//! Any other scheme would be handed to whatever the system opens it with,
//! behind link text that reads like a web page: `smb://` mounts a share,
//! connecting to the sender's host with the reader's login name; `file:`
//! opens a local file or app; an app's scheme (`ms-word:ofe|u|https://…`)
//! starts that app on what it names. So the rendered markdown links to the
//! web and mail only, and each frontend checks again when a link is
//! clicked ([`is_followable`]), as the original view's helpers do.

use pulldown_cmark::{Event, Parser, Tag, TagEnd};

/// The schemes a link from a message may have.
const FOLLOWABLE: [&str; 3] = ["https:", "http:", "mailto:"];

/// Passes before the markdown must have settled. Unlinking can leave
/// brackets that read as a link on the next pass; real mail settles in one.
const MAX_PASSES: usize = 8;

/// Whether a link from a message may be followed: `http:`, `https:` or
/// `mailto:`, in any case.
///
/// ```rust
/// use neverlight_mail_html_safe_md::is_followable;
/// assert!(is_followable("https://shop.example/"));
/// assert!(is_followable("MAILTO:a@example.com"));
/// assert!(!is_followable("smb://files.example/share"));
/// assert!(!is_followable("file:///etc/hosts"));
/// ```
pub fn is_followable(url: &str) -> bool {
    let url = url.trim_start().to_ascii_lowercase();
    FOLLOWABLE.iter().any(|scheme| url.starts_with(scheme))
}

/// A line break as htmd writes it inside link text. A sender's own
/// `&#10;` comes out escaped (`\&#10;`), so it is never read as one.
const LINK_TEXT_BREAK: &str = "&#10;";

/// A link's text on one line (#287): a link around whole blocks (a promo
/// tile's heading and paragraph) brings their breaks into its text, which
/// a renderer that doesn't decode entities shows as `&#10;`. Each break and
/// run of whitespace becomes one space, and the ends are trimmed.
pub(crate) fn link_text_one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut space = false;
    while let Some(ch) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix('\\') {
            // An escape keeps the character it escapes, `\&` included.
            let escaped = after.chars().next().map_or(0, char::len_utf8);
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push_str(&rest[..1 + escaped]);
            rest = &after[escaped..];
            continue;
        }
        if let Some(after) = rest.strip_prefix(LINK_TEXT_BREAK) {
            space = true;
            rest = after;
            continue;
        }
        rest = &rest[ch.len_utf8()..];
        if ch.is_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(ch);
    }
    out
}

/// `md` with every link whose target isn't [`is_followable`] replaced by
/// its text. Repeats until a pass changes nothing; if it never settles,
/// every link goes.
pub(crate) fn unlink_unfollowable(md: &str) -> String {
    let mut current = md.to_string();
    for _ in 0..MAX_PASSES {
        let next = unlink_pass(&current, is_followable);
        if next == current {
            return current;
        }
        current = next;
    }
    unlink_pass(&current, |_| false)
}

/// One pass: each link `keep` refuses, as the markdown between its
/// brackets (nothing, for a link with no text).
fn unlink_pass(md: &str, keep: impl Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(md.len());
    let mut copied = 0;
    // The refused link being read: its whole source, and its content's.
    let mut open: Option<(std::ops::Range<usize>, Option<std::ops::Range<usize>>)> = None;
    for (event, range) in Parser::new(md).into_offset_iter() {
        match (&event, &mut open) {
            (Event::Start(Tag::Link { dest_url, .. }), None) if !keep(dest_url) => {
                open = Some((range, None));
            }
            (Event::End(TagEnd::Link), Some((link, content))) => {
                out.push_str(&md[copied..link.start]);
                if let Some(content) = content {
                    out.push_str(&md[content.clone()]);
                }
                copied = link.end;
                open = None;
            }
            (_, Some((_, content))) => {
                let start = content.as_ref().map_or(range.start, |c| c.start);
                *content = Some(start..range.end);
            }
            _ => {}
        }
    }
    out.push_str(&md[copied..]);
    out
}

#[cfg(test)]
#[path = "links_tests.rs"]
mod tests;
