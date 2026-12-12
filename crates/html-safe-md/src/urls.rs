//! Bare URLs in rendered markdown: long ones shown as their domain,
//! markdown escapes undone.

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
            out.push_str(&unescaped(url));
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
    // Counted once: recounting per trimmed char was quadratic, and a URL
    // ending in a few hundred thousand ')' stalled rendering (#31). Only
    // punctuation and ')' are trimmed, so the '(' count doesn't change.
    let opens = s[..end].matches('(').count();
    let mut closes = s[..end].matches(')').count();
    while let Some(last) = s[..end].chars().next_back() {
        let unbalanced_paren = last == ')' && closes > opens;
        if !(matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*') || unbalanced_paren) {
            break;
        }
        if last == ')' {
            closes -= 1;
        }
        end -= last.len_utf8();
    }
    end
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

/// The URL with markdown's backslash escapes (`\&`, `\_`) undone.
fn unescaped(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    let mut chars = url.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' || !chars.peek().is_some_and(char::is_ascii_punctuation) {
            out.push(c);
        }
    }
    out
}

/// The URL as a markdown link target: unescaped, parentheses
/// percent-encoded so they can't end the target early.
fn link_target(url: &str) -> String {
    unescaped(url).replace('(', "%28").replace(')', "%29")
}
