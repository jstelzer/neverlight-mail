//! Bound how deeply the sender's HTML nests, before it is parsed (#131).
//!
//! html5ever's tree builder checks element scope against the stack of open
//! elements, so parsing is quadratic in nesting depth: 100,000 nested
//! `<div>` (500 KB, under the input cap) took about 10 s for each of the two
//! renders. `depth` caps nesting after ammonia, where the HTML is
//! well-formed; this caps it before, on HTML that may be anything.
//!
//! A scanner can't reproduce the parser, so it errs one way: it never counts
//! an element the parser wouldn't have open (that would drop real mail's
//! tags), and may miss some the parser would (which only loosens the bound).
//! So it doesn't count:
//! - elements whose end is implied, which don't nest (`<p>`, `<li>`, `<td>`,
//!   `<option>`, …), nor `<html>`, `<head>`, `<body>`, or void elements;
//! - an `<a>`, `<nobr>` or `<button>` straight inside one of its own: the
//!   parser closes the first. With a block between them it doesn't (the
//!   adoption agency keeps a copy of the first open), so those count;
//! - anything inside comments, or in raw-text elements (`<script>`,
//!   `<style>`, `<textarea>`, …), which hold no elements.
//!
//! An end tag closes the innermost open element of its name and everything
//! inside it, as the parser does for most elements; one with no open element
//! of its name is passed on untouched. Past [`MAX_RAW_DEPTH`] counted
//! elements, a start tag is dropped, and the end tag that closes it.
//!
//! Real mail nests a few dozen levels, and `depth` drops tags past 100 after
//! ammonia anyway, so the cap is set well above that: it changes no output
//! below it.

use std::collections::HashMap;

/// The deepest counted nesting passed to the parser.
pub(crate) const MAX_RAW_DEPTH: usize = 256;

/// Elements the parser never nests in themselves: a new one closes the
/// open one, or their end is implied. Not counted.
fn is_flat(name: &str) -> bool {
    matches!(
        name,
        "p" | "li"
            | "dd"
            | "dt"
            | "option"
            | "optgroup"
            | "tr"
            | "td"
            | "th"
            | "tbody"
            | "thead"
            | "tfoot"
            | "caption"
            | "colgroup"
            | "html"
            | "head"
            | "body"
    )
}

/// Elements with no content and no end tag.
fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "keygen"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
            | "image"
    )
}

/// Elements whose content is text up to their end tag, not markup.
/// `noscript` too: ammonia parses with scripting on.
fn is_raw_text(name: &str) -> bool {
    matches!(
        name,
        "script"
            | "style"
            | "xmp"
            | "iframe"
            | "noembed"
            | "noframes"
            | "noscript"
            | "textarea"
            | "title"
            | "plaintext"
    )
}

/// One opened straight inside another closes it: depth doesn't grow.
fn replaces_its_own(name: &str) -> bool {
    matches!(name, "a" | "nobr" | "button")
}

/// The open elements as the scanner counts them.
#[derive(Default)]
struct Open {
    stack: Vec<String>,
    /// How many of each name are on `stack`.
    counts: HashMap<String, usize>,
    /// Start tags dropped past the cap, by name, still to be closed. They
    /// were all opened above everything on `stack`.
    dropped: HashMap<String, usize>,
}

impl Open {
    fn has(&self, name: &str) -> bool {
        self.counts.get(name).is_some_and(|&n| n > 0)
    }

    fn in_foreign(&self) -> bool {
        self.has("svg") || self.has("math")
    }

    fn push(&mut self, name: &str) {
        self.stack.push(name.to_string());
        *self.counts.entry(name.to_string()).or_default() += 1;
    }

    /// Close the innermost `name` and everything open inside it.
    fn pop_to(&mut self, name: &str) {
        while let Some(top) = self.stack.pop() {
            if let Some(n) = self.counts.get_mut(&top) {
                *n -= 1;
            }
            if top == name {
                break;
            }
        }
        // Whatever was dropped was inside it.
        self.dropped.clear();
    }

    /// Take one dropped `name`, if there is one: its end tag goes too.
    fn take_dropped(&mut self, name: &str) -> bool {
        match self.dropped.get_mut(name) {
            Some(n) if *n > 0 => {
                *n -= 1;
                true
            }
            _ => false,
        }
    }
}

/// `html` with start tags nested deeper than `max` (as counted above)
/// dropped, with their end tags; their content is kept.
pub(crate) fn limit_raw_depth(html: &str, max: usize) -> String {
    let mut out = String::with_capacity(html.len());
    let mut open = Open::default();
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        rest = &rest[lt..];
        let Some(tag) = Tag::parse(rest) else {
            // Not a tag: a literal `<`.
            out.push('<');
            rest = &rest[1..];
            continue;
        };
        let (src, after) = rest.split_at(tag.len);
        rest = after;
        match tag.kind {
            Kind::Other => out.push_str(src),
            Kind::End => {
                if open.take_dropped(&tag.name) {
                    continue;
                }
                if open.has(&tag.name) {
                    open.pop_to(&tag.name);
                }
                out.push_str(src);
            }
            Kind::Start { self_closing } => {
                let name = tag.name.as_str();
                if is_raw_text(name) {
                    // Its content is text: pass it on unscanned.
                    out.push_str(src);
                    let end = raw_text_end(rest, name);
                    out.push_str(&rest[..end]);
                    rest = &rest[end..];
                    continue;
                }
                let adds_depth = !is_void(name)
                    && !is_flat(name)
                    && !(replaces_its_own(name)
                        && open.stack.last().is_some_and(|top| top == name))
                    && !(self_closing && open.in_foreign());
                if !adds_depth {
                    out.push_str(src);
                } else if open.stack.len() < max {
                    open.push(name);
                    out.push_str(src);
                } else {
                    *open.dropped.entry(tag.name).or_default() += 1;
                }
            }
        }
    }
    out.push_str(rest);
    out
}

/// Where a raw-text element's content ends: at its end tag (`</name`,
/// any case), or the end of the input.
fn raw_text_end(s: &str, name: &str) -> usize {
    if name == "plaintext" {
        return s.len();
    }
    let bytes = s.as_bytes();
    let mut from = 0;
    while let Some(i) = s[from..].find("</") {
        let at = from + i;
        let name_end = at + 2 + name.len();
        if bytes.len() >= name_end
            && bytes[at + 2..name_end].eq_ignore_ascii_case(name.as_bytes())
            && bytes
                .get(name_end)
                .is_none_or(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/'))
        {
            return at;
        }
        from = at + 2;
    }
    s.len()
}

enum Kind {
    Start {
        self_closing: bool,
    },
    End,
    /// A comment, doctype or processing instruction: no element.
    Other,
}

struct Tag {
    kind: Kind,
    /// Lowercased element name (empty for `Other`).
    name: String,
    /// Bytes through the closing `>` (or the end of the input).
    len: usize,
}

impl Tag {
    /// The markup at the start of `s` (which starts with `<`), as the
    /// tokenizer reads it; `None` if the `<` is text.
    fn parse(s: &str) -> Option<Tag> {
        let b = s.as_bytes();
        match b.get(1)? {
            b'!' => {
                let len = if s[2..].starts_with("--") {
                    // A comment ends at `-->`; `<!-->` and `<!--->` are
                    // empty comments.
                    ["<!-->", "<!--->"]
                        .iter()
                        .find(|e| s.starts_with(**e))
                        .map(|e| e.len())
                        .or_else(|| s[4..].find("-->").map(|i| 4 + i + 3))
                        .unwrap_or(s.len())
                } else {
                    s.find('>').map_or(s.len(), |i| i + 1)
                };
                Some(Tag {
                    kind: Kind::Other,
                    name: String::new(),
                    len,
                })
            }
            b'?' => Some(Tag {
                kind: Kind::Other,
                name: String::new(),
                len: s.find('>').map_or(s.len(), |i| i + 1),
            }),
            b'/' => {
                if !b.get(2)?.is_ascii_alphabetic() {
                    // `</>` and `</ ...>` aren't end tags; the tokenizer
                    // drops or comments them.
                    return Some(Tag {
                        kind: Kind::Other,
                        name: String::new(),
                        len: s.find('>').map_or(s.len(), |i| i + 1),
                    });
                }
                let (name, len, _) = scan_tag(s, 2);
                Some(Tag {
                    kind: Kind::End,
                    name,
                    len,
                })
            }
            c if c.is_ascii_alphabetic() => {
                let (name, len, self_closing) = scan_tag(s, 1);
                Some(Tag {
                    kind: Kind::Start { self_closing },
                    name,
                    len,
                })
            }
            _ => None,
        }
    }
}

/// From the name at `start`: the lowercased name, the tag's length through
/// `>`, and whether it ends `/>`. Attribute values are quoted only when the
/// quote opens the value, as in the tokenizer; a quote anywhere else is
/// literal.
fn scan_tag(s: &str, start: usize) -> (String, usize, bool) {
    let b = s.as_bytes();
    let mut i = start;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'/' && b[i] != b'>' {
        i += 1;
    }
    let name = s[start..i].to_ascii_lowercase();
    let mut after_equals = false;
    while i < b.len() {
        match b[i] {
            b'>' => return (name, i + 1, i > 0 && b[i - 1] == b'/'),
            b'=' => after_equals = true,
            q @ (b'"' | b'\'') if after_equals => {
                i = s[i + 1..].find(q as char).map_or(b.len(), |j| i + 1 + j);
                after_equals = false;
            }
            c if c.is_ascii_whitespace() => {}
            _ => after_equals = false,
        }
        i += 1;
    }
    (name, b.len(), false)
}

#[cfg(test)]
#[path = "raw_depth_tests.rs"]
mod tests;
