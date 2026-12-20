//! The sender check a message's original is trusted on (#215): DMARC, as
//! the account's own server recorded it in the topmost `Authentication-Results`
//! header (RFC 8601). Lower ones were added before the message reached that
//! server, so anyone could have written them.

/// What the topmost `Authentication-Results` says about DMARC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dmarc {
    /// `dmarc=pass` for this From domain (`header.from`), lowercased.
    Pass { domain: String },
    /// `dmarc=pass` with no `header.from`: which domain passed isn't said.
    PassUnnamed,
    /// Any other result: `fail`, `none`, `temperror`, `permerror`.
    Result(String),
    /// No header, or none with a DMARC result.
    Missing,
}

impl Dmarc {
    /// Read the topmost of `headers`, in message order (the first).
    pub(crate) fn from_headers(headers: &[String]) -> Self {
        headers.first().map_or(Self::Missing, |h| Self::parse(h))
    }

    /// One `Authentication-Results` value: `authserv-id; method=result
    /// ptype.property=value ...; ...`, comments in parentheses.
    pub(crate) fn parse(value: &str) -> Self {
        let text = without_comments(value);
        let mut results = text.split(';').skip(1).filter_map(dmarc_result);
        results.next().unwrap_or(Self::Missing)
    }
}

/// A `dmarc=...` result statement, if `statement` is one.
fn dmarc_result(statement: &str) -> Option<Dmarc> {
    let mut words = statement.split_whitespace();
    let (method, result) = words.next()?.split_once('=')?;
    if !method.eq_ignore_ascii_case("dmarc") {
        return None;
    }
    let result = unquote(result).to_ascii_lowercase();
    if result != "pass" {
        return Some(Dmarc::Result(result));
    }
    let domain = words.find_map(|w| {
        let (key, value) = w.split_once('=')?;
        key.eq_ignore_ascii_case("header.from")
            .then(|| unquote(value).to_ascii_lowercase())
    });
    Some(match domain {
        Some(domain) if !domain.is_empty() => Dmarc::Pass { domain },
        _ => Dmarc::PassUnnamed,
    })
}

fn unquote(value: &str) -> &str {
    value.trim().trim_matches('"')
}

/// `value` with its parenthesized comments (nested, with `\` escapes) as spaces.
fn without_comments(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut depth = 0usize;
    let mut escaped = false;
    let mut quoted = false;
    for c in value.chars() {
        if escaped {
            escaped = false;
            if depth == 0 {
                out.push(c);
            }
            continue;
        }
        match c {
            '\\' => escaped = true,
            '"' if depth == 0 => {
                quoted = !quoted;
                out.push(c);
            }
            '(' if !quoted => depth += 1,
            ')' if !quoted && depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    out.push(' ');
                }
            }
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
#[path = "dmarc_tests.rs"]
mod tests;
