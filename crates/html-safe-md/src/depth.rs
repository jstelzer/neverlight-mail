//! Bound how deeply sanitized HTML nests (#31).
//!
//! htmd walks the document recursively: a hostile message nesting a few
//! thousand `<blockquote>` or `<b>` overflows a thread's stack, and Rust
//! aborts the process on a stack overflow rather than unwinding. Real mail
//! nests a few dozen levels at most (long quoted-reply chains), so elements
//! deeper than [`MAX_DEPTH`] lose their tags and keep their text.
//!
//! This runs on ammonia's output, which is well-formed: only allowed tags,
//! every one closed explicitly, attributes double-quoted, `<` in text escaped,
//! no comments. A tag scanner is exact there, where it wouldn't be on the
//! sender's HTML.

/// The deepest element nesting passed on; deeper tags are dropped.
pub(crate) const MAX_DEPTH: usize = 100;

/// Elements with no content and no closing tag.
fn is_void(name: &str) -> bool {
    matches!(
        name,
        "br" | "hr"
            | "img"
            | "wbr"
            | "input"
            | "col"
            | "area"
            | "base"
            | "link"
            | "meta"
            | "source"
            | "track"
    )
}

/// `html` with every element nested deeper than `max` unwrapped: its tags
/// dropped, its content kept.
pub(crate) fn limit_depth(html: &str, max: usize) -> String {
    let mut out = String::with_capacity(html.len());
    // Per open element: whether its tags were kept.
    let mut open: Vec<bool> = Vec::new();
    let mut kept_depth: usize = 0;
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let tag_src = &rest[lt..];
        let len = tag_len(tag_src);
        let tag = &tag_src[..len];
        rest = &tag_src[len..];
        let closing = tag.starts_with("</");
        let name = tag_name(tag);
        if closing {
            // Well-formed input: this closes the innermost open element.
            if open.pop().unwrap_or(true) {
                kept_depth = kept_depth.saturating_sub(1);
                out.push_str(tag);
            }
        } else if is_void(&name) || tag.ends_with("/>") {
            // Adds no nesting: kept where its parent was.
            if open.last().copied().unwrap_or(true) {
                out.push_str(tag);
            }
        } else {
            let keep = kept_depth < max;
            if keep {
                kept_depth += 1;
                out.push_str(tag);
            }
            open.push(keep);
        }
    }
    out.push_str(rest);
    out
}

/// Length of the tag at the start of `s` (which starts with `<`), through
/// its `>`; quoted attribute values may hold `>`. The rest of `s` if it never
/// closes.
fn tag_len(s: &str) -> usize {
    let mut in_quote = false;
    for (i, b) in s.bytes().enumerate() {
        match b {
            b'"' => in_quote = !in_quote,
            b'>' if !in_quote => return i + 1,
            _ => {}
        }
    }
    s.len()
}

/// The lowercased element name of a tag: `<a href=…>` → `a`, `</p>` → `p`.
fn tag_name(tag: &str) -> String {
    tag.trim_start_matches('<')
        .trim_start_matches('/')
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

#[cfg(test)]
#[path = "depth_tests.rs"]
mod tests;
