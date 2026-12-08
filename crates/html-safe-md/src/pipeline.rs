//! Internal pipeline stages: pre-processing, sanitization, post-processing.
//!
//! These are pure functions that transform HTML or markdown strings. None of
//! them are public — they're called by the top-level `sanitize_html_with`,
//! `render_email_with`, and `render_email_plain` functions in `lib.rs`.

use std::collections::HashSet;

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
fn floor_char_boundary(s: &str, index: usize) -> usize {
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
fn has_text(fragment: &str) -> bool {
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

/// Strip HTML down to semantic content using an allowlist.
pub(crate) fn clean_html(html: &str, config: &Config) -> String {
    let mut tags: HashSet<&str> = ALLOWED_TAGS.iter().copied().collect();
    let extras: Vec<&str> = config.extra_tags.iter().map(|s| s.as_str()).collect();
    tags.extend(extras);
    ammonia::Builder::new().tags(tags).clean(html).to_string()
}

/// Post-process markdown output from html2md.
///
/// - Drops markdown links where the URL exceeds MAX_URL_LEN (keeps link text)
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
                if url.len() > MAX_URL_LEN {
                    out.push_str(&text);
                } else {
                    out.push('[');
                    out.push_str(&text);
                    out.push_str("](");
                    out.push_str(&url);
                    out.push(')');
                }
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

/// Bare URLs longer than this are shown as their domain.
const BARE_URL_DISPLAY_MAX: usize = 50;

/// Show long bare URLs as a link labelled with their domain:
/// `https://x.hubspotlinks.com/Ctc/…` becomes `[hubspotlinks.com/…](https://…)`.
/// Tracking links run to hundreds of characters and bury the text around
/// them; the full address stays the link target. Link text that is itself a
/// long URL is shortened the same way. Existing link targets, short URLs and
/// fenced code are left alone.
pub(crate) fn shorten_bare_urls(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut in_fence = false;
    for line in md.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
        }
        if in_fence {
            out.push_str(line);
        } else {
            shorten_line(line, &mut out);
        }
    }
    out
}

fn shorten_line(line: &str, out: &mut String) {
    let mut rest = line;
    while let Some(start) = find_url_start(rest) {
        let (before, from_url) = rest.split_at(start);
        let url_len = url_extent(from_url);
        let url = &from_url[..url_len];
        let after = &from_url[url_len..];

        // A link target, `](url)`: leave it and everything up to its `)`.
        if before.ends_with("](") {
            let close = after.find(')').map_or(after.len(), |i| i + 1);
            out.push_str(before);
            out.push_str(url);
            out.push_str(&after[..close]);
            rest = &after[close..];
            continue;
        }
        if url.chars().count() <= BARE_URL_DISPLAY_MAX {
            out.push_str(before);
            out.push_str(url);
            rest = after;
            continue;
        }
        let label = display_label(url);
        // Link text that is the URL itself: shorten the text, keep the link.
        if before.ends_with('[') && after.starts_with("](") {
            out.push_str(before);
            out.push_str(&label);
            rest = after;
            continue;
        }
        // An autolink, `<url>`: replace the brackets too.
        let (before, after) = match (before.strip_suffix('<'), after.strip_prefix('>')) {
            (Some(b), Some(a)) => (b, a),
            _ => (before, after),
        };
        out.push_str(before);
        out.push('[');
        out.push_str(&label);
        out.push_str("](");
        out.push_str(&link_target(url));
        out.push(')');
        rest = after;
    }
    out.push_str(rest);
}

/// Where the next `http://` or `https://` URL starts.
fn find_url_start(s: &str) -> Option<usize> {
    let lower = s.to_ascii_lowercase();
    [lower.find("https://"), lower.find("http://")]
        .into_iter()
        .flatten()
        .min()
}

/// Length of the URL at the start of `s`: up to whitespace or a delimiter,
/// minus trailing punctuation and an unbalanced closing paren.
fn url_extent(s: &str) -> usize {
    let mut end = s
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '[' | ']'))
        .unwrap_or(s.len());
    loop {
        let url = &s[..end];
        let Some(last) = url.chars().last() else {
            return end;
        };
        let unbalanced_paren = last == ')' && url.matches(')').count() > url.matches('(').count();
        if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*') || unbalanced_paren {
            end -= last.len_utf8();
        } else {
            return end;
        }
    }
}

/// `host/…`, without a leading `www.`.
fn display_label(url: &str) -> String {
    let after_scheme = url.split_once("://").map_or(url, |(_, r)| r);
    let host = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(after_scheme);
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    format!("{host}/…")
}

/// The URL as a markdown link target: markdown escapes undone, parentheses
/// percent-encoded so they can't end the target early.
fn link_target(url: &str) -> String {
    let mut target = String::with_capacity(url.len());
    let mut chars = url.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek().is_some_and(|n| n.is_ascii_punctuation()) => {}
            '(' => target.push_str("%28"),
            ')' => target.push_str("%29"),
            _ => target.push(c),
        }
    }
    target
}
