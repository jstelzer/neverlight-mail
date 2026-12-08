//! Rejoin plain text that the sender's mailer hard-wrapped at a fixed width.
//!
//! Many mailers wrap plain-text parts at 72–78 columns. Shown in a wider or
//! narrower pane, the breaks land mid-sentence. This joins a line to the
//! next when the line was evidently broken for width: the next line's first
//! word would have pushed it past the body's wrap width. Short lines
//! (greetings, signatures, addresses) and block structure (lists, quotes,
//! fences, rules) keep their breaks.

/// Narrowest wrap width recognized. Bodies whose lines are all shorter
/// weren't wrapped for width.
const MIN_WRAP: usize = 60;

/// Widest wrap width recognized. Lines longer than this weren't wrapped.
const MAX_WRAP: usize = 80;

/// How far below the wrap width a line can end and still count as wrapped.
const NEAR_WRAP: usize = 15;

/// Indentation from which lines are preformatted (code, aligned columns).
const PREFORMATTED_INDENT: usize = 4;

/// Lines near the wrap width needed before a body counts as wrapped.
const MIN_WRAPPED_LINES: usize = 3;

/// Rejoin hard-wrapped paragraphs; text that wasn't wrapped is returned as is.
pub(crate) fn unwrap_hard_wrapped(text: &str) -> String {
    let lines: Vec<Line> = text
        .split('\n')
        .map(|l| Line::parse(l.strip_suffix('\r').unwrap_or(l)))
        .collect();
    let Some(width) = wrap_width(&lines) else {
        return text.to_string();
    };

    let mut out = String::with_capacity(text.len());
    let mut in_fence = false;
    let mut joining = false;
    for (i, line) in lines.iter().enumerate() {
        if line.is_fence() {
            in_fence = !in_fence;
        }
        if joining {
            out.push(' ');
            out.push_str(line.body.trim());
        } else {
            out.push_str(line.raw.trim_end());
        }
        joining = !in_fence
            && !line.is_fence()
            && lines
                .get(i + 1)
                .is_some_and(|next| wrapped_before(line, next, width));
        if !joining && i + 1 < lines.len() {
            out.push('\n');
        }
    }
    out
}

/// A line split into its quote prefix (`> > `) and the text after it.
struct Line<'a> {
    raw: &'a str,
    quote_depth: usize,
    body: &'a str,
}

impl<'a> Line<'a> {
    fn parse(raw: &'a str) -> Self {
        let mut quote_depth = 0;
        let mut body = raw;
        while let Some(rest) = body.trim_start().strip_prefix('>') {
            quote_depth += 1;
            body = rest.strip_prefix(' ').unwrap_or(rest);
        }
        Line {
            raw,
            quote_depth,
            body,
        }
    }

    fn len(&self) -> usize {
        self.raw.trim_end().chars().count()
    }

    fn is_blank(&self) -> bool {
        self.body.trim().is_empty()
    }

    fn indent(&self) -> usize {
        self.body.len() - self.body.trim_start().len()
    }

    fn is_fence(&self) -> bool {
        self.body.trim_start().starts_with("```")
    }

    /// Starts a block of its own, so nothing joins onto it.
    fn starts_block(&self) -> bool {
        let t = self.body.trim();
        is_list_item(t)
            || t.starts_with('#')
            || t.starts_with('|')
            || t.starts_with("```")
            || t == "--"
            || is_rule(t)
    }

    fn is_list_item(&self) -> bool {
        is_list_item(self.body.trim_start())
    }
}

/// Whether the break between `line` and `next` was made for width.
fn wrapped_before(line: &Line, next: &Line, width: usize) -> bool {
    if line.is_blank() || next.is_blank() || next.starts_block() {
        return false;
    }
    if line.quote_depth != next.quote_depth || line.body.trim() == "--" {
        return false;
    }
    // A list item's wrapped lines are indented under it. Otherwise lines
    // join only at the same indent, and deep indentation is preformatted.
    let continues_item = line.is_list_item() && next.indent() > 0;
    let same_block = next.indent() == line.indent() && line.indent() < PREFORMATTED_INDENT;
    if !continues_item && !same_block {
        return false;
    }
    let first_word = next
        .body
        .split_whitespace()
        .next()
        .map_or(0, |w| w.chars().count());
    let len = line.len();
    len + 1 + first_word > width && len + NEAR_WRAP >= width
}

/// The width the body was wrapped at, if it was. The third-longest line
/// within range, so one stray long line doesn't set it.
fn wrap_width(lines: &[Line]) -> Option<usize> {
    let mut lens: Vec<usize> = lines
        .iter()
        .filter(|l| !l.is_blank())
        .map(Line::len)
        .filter(|&n| n <= MAX_WRAP)
        .collect();
    lens.sort_unstable_by(|a, b| b.cmp(a));
    let width = *lens.get(MIN_WRAPPED_LINES - 1)?;
    if width < MIN_WRAP {
        return None;
    }
    let near = lens.iter().filter(|&&n| n + NEAR_WRAP >= width).count();
    let long = lines.iter().filter(|l| l.len() > MAX_WRAP).count();
    (near >= MIN_WRAPPED_LINES && near >= 2 * long).then_some(width)
}

fn is_list_item(t: &str) -> bool {
    if ["* ", "- ", "+ ", "• "].iter().any(|m| t.starts_with(m)) {
        return true;
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && (t[digits..].starts_with(". ") || t[digits..].starts_with(") "))
}

fn is_rule(t: &str) -> bool {
    let compact: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 3
        && ['-', '=', '*', '_']
            .iter()
            .any(|&c| compact.chars().all(|x| x == c))
}

#[cfg(test)]
mod tests {
    use super::unwrap_hard_wrapped;

    /// Greedy wrap, as a mailer does it.
    fn wrap(text: &str, width: usize, prefix: &str) -> String {
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in text.split_whitespace() {
            if !line.is_empty() && prefix.len() + line.len() + 1 + word.len() > width {
                lines.push(format!("{prefix}{line}"));
                line.clear();
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.push(format!("{prefix}{line}"));
        lines.join("\n")
    }

    const PARA: &str = "The shipment left the warehouse this morning and should reach \
        the depot by Thursday, assuming the weather over the pass holds. If it doesn't, \
        we'll reroute through the valley, which adds a day but avoids the closures that \
        hit us last winter and cost the better part of a week.";

    #[test]
    fn wrapped_paragraphs_rejoin() {
        let text = format!(
            "Hi Sam,\n\n{}\n\n{}\n\nThanks,\nAlex\n",
            wrap(PARA, 72, ""),
            wrap(PARA, 72, "")
        );
        let expected = format!("Hi Sam,\n\n{PARA}\n\n{PARA}\n\nThanks,\nAlex\n");
        assert_eq!(unwrap_hard_wrapped(&text), expected);
    }

    #[test]
    fn quoted_text_rejoins_within_its_level() {
        let text = format!("Sounds good.\n\n{}\n> > Older line\n", wrap(PARA, 72, "> "));
        let expected = format!("Sounds good.\n\n> {PARA}\n> > Older line\n");
        assert_eq!(unwrap_hard_wrapped(&text), expected);
    }

    #[test]
    fn list_items_rejoin_their_continuations_but_not_each_other() {
        let item = wrap(&format!("- {PARA}"), 72, "");
        let item = item.replace('\n', "\n  ");
        let text = format!("{item}\n- Second item\n\n{}", wrap(PARA, 72, ""));
        let expected = format!("- {PARA}\n- Second item\n\n{PARA}");
        assert_eq!(unwrap_hard_wrapped(&text), expected);
    }

    #[test]
    fn unwrapped_text_is_unchanged() {
        let text = format!("{PARA}\n\n{PARA}\n\nShort line\nAnother short line\n");
        assert_eq!(unwrap_hard_wrapped(&text), text);
        let address = "Alex Doe\n2 Main Street\nSpringfield\n";
        assert_eq!(unwrap_hard_wrapped(address), address);
    }

    #[test]
    fn fences_signatures_and_indented_text_keep_their_breaks() {
        let code = "```\nlet total = subtotal + tax + shipping + handling + insurance + fees;\nprint(total)\n```";
        let indented =
            "    preformatted text that runs fairly long, close to the width\n    second";
        let text = format!(
            "{}\n\n{code}\n\n{indented}\n\n--\nAlex Doe, Logistics, Springfield Regional Distribution\n",
            wrap(PARA, 72, "")
        );
        let expected = format!(
            "{PARA}\n\n{code}\n\n{indented}\n\n--\nAlex Doe, Logistics, Springfield Regional Distribution\n"
        );
        assert_eq!(unwrap_hard_wrapped(&text), expected);
    }
}
