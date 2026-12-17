//! Plain parts not worth showing (#233, #285): a stub such as "view this
//! email in your browser", or the HTML version's own source. `render_email`
//! and `render_email_plain` show the HTML instead when there is one.

/// Returns true if the plain-text part looks like a stub or tracking junk
/// rather than real email content.
///
/// Heuristics:
/// - Empty or whitespace-only
/// - Under 40 characters
/// - Two or fewer lines
/// - Mostly markup: the HTML version's stylesheet or tags as text (#285)
pub fn is_junk_plain(s: &str) -> bool {
    let t = s.trim();
    t.is_empty() || t.len() < 40 || t.lines().count() <= 2 || is_mostly_markup(t)
}

/// More than half the non-blank lines are CSS or HTML. A message quoting a
/// little code stays text; one whose plain part is its HTML's source
/// (hundreds of lines of stylesheet before the text) doesn't.
fn is_mostly_markup(t: &str) -> bool {
    let (mut lines, mut markup) = (0usize, 0usize);
    for line in t.lines().map(str::trim).filter(|line| !line.is_empty()) {
        lines += 1;
        if is_markup_line(line) {
            markup += 1;
        }
    }
    markup * 2 > lines
}

/// A CSS rule's start or end, an at-rule, a declaration, or an HTML tag
/// (`<h1 style=...`, `</div>`, or the `...">` closing a tag split across
/// lines). Not an autolink (`<https://...>`) or a quoted line (`> ...`).
fn is_markup_line(line: &str) -> bool {
    line.ends_with('{')
        || line.starts_with('}')
        || line.starts_with('@')
        || line.ends_with(';')
        || line.ends_with("\">")
        || starts_with_tag(line)
}

fn starts_with_tag(line: &str) -> bool {
    let Some(rest) = line.strip_prefix('<') else {
        return false;
    };
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let name_len = rest.bytes().take_while(u8::is_ascii_alphanumeric).count();
    name_len > 0
        && rest[name_len..]
            .chars()
            .next()
            .is_none_or(|next| next.is_whitespace() || next == '>' || next == '/')
}

#[cfg(test)]
#[path = "junk_tests.rs"]
mod tests;
