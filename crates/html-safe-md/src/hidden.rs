//! Drop what the sender hid (#288).
//!
//! Mail hides blocks with an inline `display: none` or the `hidden`
//! attribute: a preheader written for the inbox list, a mobile copy of a
//! block a stylesheet swaps in on small screens. A mail client hides them.
//! The safe view drops `style` with every other attribute, so it showed
//! them, and a mobile copy appeared next to the block it stands in for (an
//! order number twice).
//!
//! An element is hidden when its `hidden` attribute is set, or when its
//! inline style's `display` comes out `none` (the last declaration wins,
//! unless an earlier one is `!important` and it isn't). Only those two:
//! nothing inside them can show again. `visibility: hidden` can be undone by
//! a descendant, and zero sizes or colours are layout, not a statement that
//! the block is hidden; those stay.
//!
//! The elements must go with their content, and only theirs, so this needs
//! the parser's view of where an element ends. A tokenizer guesses wrong:
//! `<p hidden>a<p>b` ends the hidden paragraph at the second `<p>`, which
//! only the parser knows. So the HTML is parsed first (html5ever, through
//! ammonia with `style` and `hidden` kept), and its serialization, where
//! every element that isn't void has its own end tag, is what lol_html
//! removes the hidden elements from. The rest of the pipeline then runs on
//! the result as on the sender's HTML.
//!
//! If nothing visible would be left (a message that a stylesheet reveals
//! entirely), everything is shown, as before: a blank message reads as
//! broken.

use std::collections::HashSet;

use lol_html::{RewriteStrSettings, element, rewrite_str};

use crate::pipeline::{has_text, serialize_bounded};
use crate::{ALLOWED_TAGS, Config};

/// Layout tags the pipeline strips later but that carry the hiding in real
/// mail, kept through the first parse so their styles are seen. A tag not
/// listed here is unwrapped by that parse, its content kept: what it hid is
/// shown, as before.
const LAYOUT_TAGS: &[&str] = &[
    "div", "span", "table", "thead", "tbody", "tfoot", "tr", "td", "th", "caption", "center",
    "section", "article", "header", "footer", "nav", "aside", "main", "font", "label",
];

/// The HTML without the elements its sender hid, or as it was when it has
/// none, or when dropping them would leave no text.
pub(crate) fn drop_hidden(html: &str, config: &Config) -> String {
    let lower = html.to_ascii_lowercase();
    if !lower.contains("display") && !lower.contains("hidden") {
        return html.to_string();
    }
    let parsed = parse(html, config);
    let Ok(dropped) = rewrite_str(
        &parsed,
        RewriteStrSettings::new().append_element_content_handler(element!(
            "[style], [hidden]",
            |el| {
                let hidden = el.has_attribute("hidden")
                    || el.get_attribute("style").is_some_and(|s| hides(&s));
                if hidden {
                    el.remove();
                }
                Ok(())
            }
        )),
    ) else {
        // lol_html refused the parser's own output: show everything.
        return html.to_string();
    };
    if has_text(&dropped) || !has_text(&parsed) {
        dropped
    } else {
        html.to_string()
    }
}

/// The HTML as html5ever parses it, every element ended explicitly, with the
/// tags the pipeline reads and the attributes that hide kept.
///
/// Only as markers, a few bytes each: a style that hides becomes
/// `display:none`, any other is dropped, and `hidden` loses its value. The
/// parser copies a misnested formatting element (`<b>`, `<font>`, …) with
/// its attributes each time it reopens it, so a long style kept as sent
/// would be written out once per copy, far past the input cap. The other
/// attributes the pipeline reads (`href`, `title`) are copied the same way,
/// so the output is cut where `clean_html`'s is (#290).
fn parse(html: &str, config: &Config) -> String {
    let mut tags: HashSet<&str> = ALLOWED_TAGS.iter().chain(LAYOUT_TAGS).copied().collect();
    tags.extend(config.extra_tags.iter().map(String::as_str));
    let doc = ammonia::Builder::new()
        .tags(tags)
        .add_generic_attributes(["style", "hidden"])
        .attribute_filter(|_, attribute, value| match attribute {
            "style" if hides(value) => Some(HIDES.into()),
            "style" => None,
            "hidden" => Some("".into()),
            _ => Some(value.into()),
        })
        .clean(html);
    serialize_bounded(&doc, config)
}

/// The style a hidden element carries out of [`parse`].
const HIDES: &str = "display:none";

/// Whether an inline style sets `display: none`, as the cascade within one
/// `style` attribute decides it.
pub(crate) fn hides(style: &str) -> bool {
    let mut display: Option<(String, bool)> = None;
    for declaration in style.split(';') {
        let Some((property, value)) = declaration.split_once(':') else {
            continue;
        };
        if !property.trim().eq_ignore_ascii_case("display") {
            continue;
        }
        let value = value.trim().to_ascii_lowercase();
        let (value, important) = match value.strip_suffix("important") {
            Some(rest) if rest.trim_end().ends_with('!') => (
                rest.trim_end().trim_end_matches('!').trim_end().to_string(),
                true,
            ),
            _ => (value, false),
        };
        let overridden = matches!(display, Some((_, true))) && !important;
        if !overridden {
            display = Some((value, important));
        }
    }
    display.is_some_and(|(value, _)| value == "none")
}

#[cfg(test)]
#[path = "hidden_tests.rs"]
mod tests;
