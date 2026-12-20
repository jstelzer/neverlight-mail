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
    /// ptype.property=value ...; ...`, with comments in parentheses and
    /// quoted strings. A value that doesn't parse, or that holds more than one
    /// DMARC result, is `Missing`: a sender can put text in a quoted value
    /// (`smtp.mailfrom`), so nothing is read from one but as that value.
    pub(crate) fn parse(value: &str) -> Self {
        let Some(statements) = statements(value) else {
            return Self::Missing;
        };
        let mut results = statements.iter().skip(1).filter_map(|s| dmarc_result(s));
        match (results.next(), results.next()) {
            (Some(result), None) => result,
            _ => Self::Missing,
        }
    }
}

/// A `dmarc=...` result statement, if `words` is one.
fn dmarc_result(words: &[String]) -> Option<Dmarc> {
    let (method, result) = words.first()?.split_once('=')?;
    if !method.eq_ignore_ascii_case("dmarc") {
        return None;
    }
    let result = result.to_ascii_lowercase();
    if result != "pass" {
        return Some(Dmarc::Result(result));
    }
    let mut domains = words[1..].iter().filter_map(|w| {
        let (key, value) = w.split_once('=')?;
        key.eq_ignore_ascii_case("header.from")
            .then(|| value.trim().to_ascii_lowercase())
    });
    Some(match (domains.next(), domains.next()) {
        (Some(domain), None) if !domain.is_empty() => Dmarc::Pass { domain },
        _ => Dmarc::PassUnnamed,
    })
}

/// The value's `;`-separated statements, each as its words: split only
/// outside quoted strings and comments, comments dropped, a quoted string
/// part of its word without its quotes and escapes. `None` if a quote or
/// comment isn't closed.
fn statements(value: &str) -> Option<Vec<Vec<String>>> {
    let mut statements = vec![Vec::new()];
    let mut word = String::new();
    let mut depth = 0usize;
    let mut quoted = false;
    let mut chars = value.chars();
    let end_word = |word: &mut String, statements: &mut Vec<Vec<String>>| {
        if !word.is_empty()
            && let Some(last) = statements.last_mut()
        {
            last.push(std::mem::take(word));
        }
    };
    while let Some(c) = chars.next() {
        if c == '\\' && (quoted || depth > 0) {
            let escaped = chars.next()?;
            if quoted {
                word.push(escaped);
            }
            continue;
        }
        if quoted {
            if c == '"' {
                quoted = false;
            } else {
                word.push(c);
            }
            continue;
        }
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    end_word(&mut word, &mut statements);
                }
            }
            ')' => return None,
            _ if depth > 0 => {}
            '"' => quoted = true,
            ';' => {
                end_word(&mut word, &mut statements);
                statements.push(Vec::new());
            }
            c if c.is_whitespace() => end_word(&mut word, &mut statements),
            c => word.push(c),
        }
    }
    if quoted || depth > 0 {
        return None;
    }
    end_word(&mut word, &mut statements);
    Some(statements)
}

#[cfg(test)]
#[path = "dmarc_tests.rs"]
mod tests;
