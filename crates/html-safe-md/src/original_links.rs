//! The links in a message's original HTML (#36), for a renderer that shows
//! the original as an image and lists its links beside it (the TUI).

use std::cell::RefCell;

use lol_html::{RewriteStrSettings, element, rewrite_str};

/// The schemes a listed link may have: the web and mail. Anything else
/// (`javascript:`, `data:`, `file:`) isn't listed.
const SCHEMES: [&str; 3] = ["https:", "http:", "mailto:"];

/// Every `<a href>` and `<area href>` in `html`, in order, each once, with
/// HTML entities decoded. Only web and mail links.
///
/// ```rust
/// let html = r#"<a href="https://shop.example/?a=1&amp;b=2">Sale</a> <a href="javascript:x()">x</a>"#;
/// let links = neverlight_mail_html_safe_md::original_links(html);
/// assert_eq!(links, ["https://shop.example/?a=1&b=2"]);
/// ```
pub fn original_links(html: &str) -> Vec<String> {
    let found = RefCell::new(Vec::<String>::new());
    let keep = |href: Option<String>| {
        let Some(href) = href else { return };
        let href = decode_entities(href.trim());
        let lower = href.to_ascii_lowercase();
        if SCHEMES.iter().any(|s| lower.starts_with(s)) && !found.borrow().contains(&href) {
            found.borrow_mut().push(href);
        }
    };
    let settings = RewriteStrSettings::new().append_element_content_handler(element!(
        "a[href], area[href]",
        |el| {
            keep(el.get_attribute("href"));
            Ok(())
        }
    ));
    // Unreadable HTML has no links to list; prepare_original refuses it.
    if rewrite_str(html, settings).is_err() {
        return Vec::new();
    }
    found.into_inner()
}

/// Character references in an attribute value: lol_html hands it over raw.
/// The ones links use: `&amp;` and the like, and numeric ones. An unknown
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
