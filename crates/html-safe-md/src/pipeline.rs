//! Internal pipeline stages: pre-processing, sanitization, post-processing.
//!
//! These are pure functions that transform HTML or markdown strings. None of
//! them are public — they're called by the top-level `sanitize_html_with`,
//! `render_email_with`, and `render_email_plain` functions in `lib.rs`.

use std::collections::HashSet;

use crate::depth::{MAX_DEPTH, limit_depth};
use crate::{ALLOWED_TAGS, Config, MAX_URL_LEN};

/// Block tags ammonia strips whose end should still end the line.
fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "table"
            | "div"
            | "section"
            | "article"
            | "footer"
            | "header"
            | "nav"
            | "aside"
            | "main"
            | "center"
    )
}

/// How far past a cell's start to look for its end when deciding whether it
/// is a short data cell. Bounds the lookahead, so nested layout tables stay
/// linear.
const DATA_CELL_LOOKAHEAD: usize = 2048;

/// Longest text a data cell can hold and still have its paragraph unwrapped.
const DATA_CELL_MAX_TEXT: usize = 120;

/// Mark where stripped layout tags separated content, before ammonia
/// removes them.
///
/// Without this, text from adjacent cells and blocks collapses into one
/// line. A row's cells are joined by spaces ("Subtotal $59.85") and each row
/// starts a new line; a block end ends the line. Markers go inside cells,
/// because the HTML parser moves anything between rows out of the table.
/// Layout mail nests blocks deeply, so a run of block ends with no text
/// between them adds a single break, not one per tag. A short cell holding
/// one paragraph is a data cell: its `<p>` is dropped so the row stays one
/// line. Long cells keep their paragraphs (a newsletter's body is one cell).
pub(crate) fn prep_block_breaks(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 1024);
    let mut rest = html;
    // The last thing emitted is a break with no text after it.
    let mut at_break = false;
    // A row opened and its first cell hasn't yet.
    let mut row_pending = false;
    // Inside a data cell, whose paragraph tags are dropped.
    let mut in_data_cell = false;
    while let Some(pos) = rest.find('<') {
        let text = &rest[..pos];
        if has_text(text) {
            at_break = false;
        }
        out.push_str(text);
        let Some(len) = rest[pos..].find('>') else {
            // Malformed: keep the rest as is.
            out.push_str(&rest[pos..]);
            rest = "";
            break;
        };
        let tag_src = &rest[pos..=pos + len];
        let inner = tag_src[1..tag_src.len() - 1].trim();
        let closing = inner.starts_with('/');
        let name = inner
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match (closing, name.as_str()) {
            (true, "td" | "th") => {
                in_data_cell = false;
                out.push(' ');
                out.push_str(tag_src);
            }
            (_, "p") if in_data_cell => {}
            (false, "tr") => {
                row_pending = true;
                out.push_str(tag_src);
            }
            (false, "td" | "th") => {
                in_data_cell = is_data_cell(&rest[pos + len + 1..]);
                out.push_str(tag_src);
                if std::mem::take(&mut row_pending) && !at_break {
                    out.push_str("<br>");
                    at_break = true;
                }
            }
            (true, tag) if is_block(tag) => {
                out.push_str(tag_src);
                if !at_break {
                    out.push_str("<br>");
                    at_break = true;
                }
            }
            _ => out.push_str(tag_src),
        }
        rest = &rest[pos + len + 1..];
    }
    out.push_str(rest);
    out
}

/// Whether the cell starting at `cell` (just after its opening tag) is a
/// short data cell: it ends within the lookahead, holds no nested table or
/// other block, at most one paragraph, and little text.
fn is_data_cell(cell: &str) -> bool {
    let window = &cell[..floor_char_boundary(cell, DATA_CELL_LOOKAHEAD)];
    let lower = window.to_ascii_lowercase();
    let Some(end) = ["</td", "</th"].iter().filter_map(|t| lower.find(t)).min() else {
        return false;
    };
    let body = &lower[..end];
    let blocks = [
        "<table",
        "<div",
        "<ul",
        "<ol",
        "<h1",
        "<h2",
        "<h3",
        "<h4",
        "<h5",
        "<h6",
        "<blockquote",
        "<pre",
    ];
    if blocks.iter().any(|b| body.contains(b)) {
        return false;
    }
    let paragraphs = body.matches("<p>").count() + body.matches("<p ").count();
    paragraphs <= 1 && visible_len(&window[..end]) <= DATA_CELL_MAX_TEXT
}

/// The largest index at or below `index` that falls on a char boundary.
pub(crate) fn floor_char_boundary(s: &str, index: usize) -> usize {
    if index >= s.len() {
        return s.len();
    }
    (0..=index)
        .rev()
        .find(|&i| s.is_char_boundary(i))
        .unwrap_or(0)
}

/// Characters of text outside tags, ignoring surrounding whitespace.
fn visible_len(fragment: &str) -> usize {
    let mut in_tag = false;
    let mut text = String::new();
    for c in fragment.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    text.split_whitespace().map(|w| w.chars().count() + 1).sum()
}

/// Whether an HTML fragment has visible text outside its tags. Non-breaking
/// spaces (spacer cells) don't count.
pub(crate) fn has_text(fragment: &str) -> bool {
    let mut in_tag = false;
    let mut text = String::new();
    for c in fragment.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    text.replace("&nbsp;", "")
        .replace("&#160;", "")
        .chars()
        .any(|c| !c.is_whitespace() && c != '\u{a0}')
}

/// Strip HTML down to semantic content using an allowlist, nested no deeper
/// than the converters can walk (`depth`).
pub(crate) fn clean_html(html: &str, config: &Config) -> String {
    let mut tags: HashSet<&str> = ALLOWED_TAGS.iter().copied().collect();
    let extras: Vec<&str> = config.extra_tags.iter().map(|s| s.as_str()).collect();
    tags.extend(extras);
    // Links to the web and mail only (#281), for both renders: a relative
    // one has no base in a message, and would open as a local path.
    let clean = ammonia::Builder::new()
        .tags(tags)
        .url_schemes(HashSet::from(["http", "https", "mailto"]))
        .url_relative(ammonia::UrlRelative::Deny)
        .clean(html);
    limit_depth(&serialize_bounded(&clean, config), MAX_DEPTH)
}

/// How many times the input cap ammonia's output may reach. Mail comes out
/// smaller than it went in (attributes and stripped tags go), so this only
/// cuts a message built to grow.
const MAX_EXPANSION: usize = 4;

/// ammonia's output, cut at [`MAX_EXPANSION`] times the input cap (#290).
///
/// The parser reopens a formatting element (`<b>`, `<a>`, `<font>`, …) left
/// open by an early paragraph end in every paragraph after it, copying its
/// attributes. The tree shares their text, but serializing writes each copy
/// in full: a 50 KB `title` and 4,000 paragraphs came out as 200 MB. Cut
/// there, the converters read a prefix of the message, in bounded memory.
pub(crate) fn serialize_bounded(doc: &ammonia::Document, config: &Config) -> String {
    let mut out = Capped {
        buf: Vec::new(),
        room: config.max_html_bytes.saturating_mul(MAX_EXPANSION),
    };
    // An error is the cap reached (writing to memory fails no other way):
    // what was written is the prefix to keep.
    let _ = doc.write_to(&mut out);
    match String::from_utf8(out.buf) {
        Ok(s) => s,
        Err(e) => {
            // Cut inside a character: keep the whole ones.
            let valid = e.utf8_error().valid_up_to();
            let mut bytes = e.into_bytes();
            bytes.truncate(valid);
            String::from_utf8(bytes).unwrap_or_default()
        }
    }
}

/// A writer that takes `room` bytes, then refuses.
struct Capped {
    buf: Vec<u8>,
    room: usize,
}

impl std::io::Write for Capped {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let take = data.len().min(self.room);
        if take == 0 && !data.is_empty() {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        self.buf.extend_from_slice(&data[..take]);
        self.room -= take;
        Ok(take)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Post-process markdown output from htmd.
///
/// - Keeps every link's target, however long: the link text is what shows,
///   and `shorten_bare_urls` shortens link text that is itself a URL
/// - Puts every link's text on one line (#287)
/// - Removes unnecessary backslash-escapes on underscores
/// - Collapses 3+ consecutive blank lines to 2
pub(crate) fn post_process_md(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut chars = md.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '[' {
            // Potential markdown link — collect [text](url)
            let mut text = String::new();
            let mut found_link = false;
            let mut depth = 1;
            for c in chars.by_ref() {
                if c == '[' {
                    depth += 1;
                    text.push(c);
                } else if c == ']' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    text.push(c);
                } else {
                    text.push(c);
                }
            }
            if chars.peek() == Some(&'(') {
                chars.next();
                let mut url = String::new();
                let mut paren_depth = 1;
                for c in chars.by_ref() {
                    if c == '(' {
                        paren_depth += 1;
                        url.push(c);
                    } else if c == ')' {
                        paren_depth -= 1;
                        if paren_depth == 0 {
                            break;
                        }
                        url.push(c);
                    } else {
                        url.push(c);
                    }
                }
                out.push('[');
                out.push_str(&crate::links::link_text_one_line(&text));
                out.push_str("](");
                out.push_str(&url);
                out.push(')');
                found_link = true;
            }
            if !found_link {
                out.push('[');
                out.push_str(&text);
                out.push(']');
            }
        } else if ch == '\\' {
            // Remove unnecessary backslash-escapes on underscores
            match chars.peek() {
                Some('_') => {
                    out.push('_');
                    chars.next();
                }
                _ => out.push(ch),
            }
        } else {
            out.push(ch);
        }
    }

    collapse_blank_lines(&strip_indentation(&out))
}

/// Drop leading whitespace left over from the source HTML's indentation, and
/// blank out whitespace-only lines. Fenced code and list items keep theirs:
/// it is their structure.
fn strip_indentation(md: &str) -> String {
    let mut in_fence = false;
    let lines: Vec<&str> = md
        .lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") {
                in_fence = !in_fence;
                return line;
            }
            if in_fence || is_list_item(trimmed) {
                return line;
            }
            if trimmed.trim_end().is_empty() {
                ""
            } else {
                trimmed
            }
        })
        .collect();
    lines.join("\n")
}

fn is_list_item(line: &str) -> bool {
    if line.starts_with("* ") || line.starts_with("- ") || line.starts_with("+ ") {
        return true;
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && line[digits..].starts_with(". ")
}

/// Post-process plain text output from html2text.
///
/// - Strips lines that are only box-drawing / decoration characters
/// - Strips reference-style link definitions where the full URL exceeds MAX_URL_LEN
/// - Collapses 3+ consecutive blank lines to 2
pub(crate) fn post_process_plain(text: &str) -> String {
    let all_lines: Vec<&str> = text.lines().collect();
    let mut keep = vec![true; all_lines.len()];

    // First pass: identify and mark long reference URLs for removal.
    // html2text wraps long URLs across multiple continuation lines.
    let mut i = 0;
    while i < all_lines.len() {
        let trimmed = all_lines[i].trim();
        if trimmed.starts_with('[') {
            if let Some(colon_pos) = trimmed.find("]: ") {
                let ref_id = &trimmed[1..colon_pos];
                if ref_id.chars().all(|c| c.is_ascii_digit()) {
                    let url_start = &trimmed[colon_pos + 3..];
                    let mut url_len = url_start.len();
                    let first_line = i;
                    let mut j = i + 1;
                    while j < all_lines.len() {
                        let next = all_lines[j].trim();
                        if !next.is_empty() && !next.starts_with('[') {
                            url_len += next.len();
                            j += 1;
                        } else {
                            break;
                        }
                    }
                    if url_len > MAX_URL_LEN {
                        for item in keep.iter_mut().take(j).skip(first_line) {
                            *item = false;
                        }
                    }
                    i = j;
                    continue;
                }
            }
        }
        i += 1;
    }

    // Second pass: filter decoration and collapse blank lines
    let mut result_lines: Vec<&str> = Vec::new();
    let mut blank_count = 0;

    for (idx, line) in all_lines.iter().enumerate() {
        if !keep[idx] {
            continue;
        }
        let trimmed = line.trim();

        // Skip lines that are pure decoration (box-drawing, dashes, underscores)
        if !trimmed.is_empty() && is_decoration(trimmed) {
            continue;
        }

        if trimmed.is_empty() {
            blank_count += 1;
            if blank_count <= 2 {
                result_lines.push(line);
            }
        } else {
            blank_count = 0;
            result_lines.push(line);
        }
    }

    result_lines.join("\n").trim().to_string()
}

/// Collapse 3+ consecutive newlines to 2 and trim.
fn collapse_blank_lines(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut newline_count = 0;
    for ch in s.chars() {
        if ch == '\n' {
            newline_count += 1;
            if newline_count <= 2 {
                result.push(ch);
            }
        } else {
            newline_count = 0;
            result.push(ch);
        }
    }
    result.trim().to_string()
}

/// True if every character is a box-drawing or decoration character.
fn is_decoration(s: &str) -> bool {
    s.chars()
        .all(|c| "─━┄┈═╌╍┅┉│┃┆┊║╎╏┇┋├┤┬┴┼╔╗╚╝╠╣╦╩╬┌┐└┘-_=|+".contains(c))
}
