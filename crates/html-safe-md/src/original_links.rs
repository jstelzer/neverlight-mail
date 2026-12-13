//! The links in a message's original HTML (#36), for a renderer that shows
//! the original as an image and lists its links beside it (the TUI).

use std::cell::RefCell;

use lol_html::{RewriteStrSettings, element, rewrite_str, text};

/// The schemes a listed link may have: the web and mail. Anything else
/// (`javascript:`, `data:`, `file:`) isn't listed.
const SCHEMES: [&str; 3] = ["https:", "http:", "mailto:"];

/// The most characters of a link's text kept.
const TEXT_CHARS: usize = 80;

/// A link in the original: where it goes, and what it says. Mail links
/// often go through a tracker's redirect, so the text is what tells them
/// apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginalLink {
    pub url: String,
    /// The link's text, whitespace collapsed, at most 80 characters; for an
    /// image link, the image's `alt`; for an `<area>`, its `alt`. Empty when
    /// it has none.
    pub text: String,
}

/// Every `<a href>` and `<area href>` in `html`, in order, each address
/// once (with the first text it has), HTML entities decoded. Only web and
/// mail links.
///
/// ```rust
/// let html = r#"<a href="https://shop.example/?a=1&amp;b=2">Big <b>sale</b></a> <a href="javascript:x()">x</a>"#;
/// let links = neverlight_mail_html_safe_md::original_links(html);
/// assert_eq!(links.len(), 1);
/// assert_eq!(links[0].url, "https://shop.example/?a=1&b=2");
/// assert_eq!(links[0].text, "Big sale");
/// ```
pub fn original_links(html: &str) -> Vec<OriginalLink> {
    let found = RefCell::new(Vec::<OriginalLink>::new());
    // The listed link whose content is being read: text goes to it.
    let current = RefCell::new(None::<usize>);
    let open = |href: Option<String>, alt: Option<String>| {
        let url = href.map(|h| decode_entities(h.trim()));
        let listed = url.filter(|url| {
            let lower = url.to_ascii_lowercase();
            SCHEMES.iter().any(|s| lower.starts_with(s))
        });
        let Some(url) = listed else {
            *current.borrow_mut() = None;
            return;
        };
        let mut found = found.borrow_mut();
        let at = match found.iter().position(|l| l.url == url) {
            // Listed with its text already: this copy adds none.
            Some(at) if !found[at].text.is_empty() => {
                *current.borrow_mut() = None;
                return;
            }
            Some(at) => at,
            None => {
                found.push(OriginalLink {
                    url,
                    text: String::new(),
                });
                found.len() - 1
            }
        };
        *current.borrow_mut() = Some(at);
        if let Some(alt) = alt {
            add_text(&mut found[at].text, &decode_entities(&alt));
        }
    };
    let add = |chunk: &str| {
        let Some(at) = *current.borrow() else { return };
        add_text(&mut found.borrow_mut()[at].text, &decode_entities(chunk));
    };
    let settings = RewriteStrSettings::new()
        .append_element_content_handler(element!("a[href]", |el| {
            open(el.get_attribute("href"), None);
            Ok(())
        }))
        .append_element_content_handler(element!("area[href]", |el| {
            open(el.get_attribute("href"), el.get_attribute("alt"));
            Ok(())
        }))
        .append_element_content_handler(text!("a[href]", |t| {
            add(t.as_str());
            Ok(())
        }))
        .append_element_content_handler(element!("a[href] img[alt]", |el| {
            if let Some(alt) = el.get_attribute("alt") {
                add(&alt);
            }
            Ok(())
        }));
    // Unreadable HTML has no links to list; prepare_original refuses it.
    if rewrite_str(html, settings).is_err() {
        return Vec::new();
    }
    let mut found = found.into_inner();
    for link in &mut found {
        link.text = link.text.trim_end().to_string();
    }
    found
}

/// Add `more`, a piece of a link's text, to what it has: whitespace
/// collapsed to single spaces (a piece may end or start mid-word), up to
/// [`TEXT_CHARS`], an ellipsis marking a cut.
fn add_text(text: &mut String, more: &str) {
    if text.ends_with('…') {
        return;
    }
    for (i, word) in more.split_whitespace().enumerate() {
        let gap = i > 0 || more.starts_with(char::is_whitespace);
        if gap && !text.is_empty() && !text.ends_with(' ') {
            text.push(' ');
        }
        let room = TEXT_CHARS.saturating_sub(text.chars().count());
        if word.chars().count() > room {
            text.extend(word.chars().take(room));
            text.push('…');
            return;
        }
        text.push_str(word);
    }
    if more.ends_with(char::is_whitespace) && !text.is_empty() && !text.ends_with(' ') {
        text.push(' ');
    }
}

/// Character references in an attribute value or text: lol_html hands them
/// over raw. The ones links use: `&amp;` and the like, the punctuation mail
/// writes as entities, and numeric ones. An unknown
/// one is left as written.
fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let Some(end) = after.find(';').filter(|&e| e <= 10) else {
            out.push('&');
            rest = after;
            continue;
        };
        let name = &after[..end];
        let decoded = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            "rarr" => Some('→'),
            "larr" => Some('←'),
            "raquo" => Some('»'),
            "laquo" => Some('«'),
            "hellip" => Some('…'),
            "mdash" => Some('—'),
            "ndash" => Some('–'),
            "lsquo" => Some('‘'),
            "rsquo" => Some('’'),
            "ldquo" => Some('“'),
            "rdquo" => Some('”'),
            "middot" => Some('·'),
            "bull" => Some('•'),
            "copy" => Some('©'),
            "reg" => Some('®'),
            "trade" => Some('™'),
            _ => numeric(name),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn numeric(name: &str) -> Option<char> {
    let digits = name.strip_prefix('#')?;
    let code = match digits.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
        None => digits.parse().ok()?,
    };
    char::from_u32(code)
}

#[cfg(test)]
#[path = "original_links_tests.rs"]
mod tests;
