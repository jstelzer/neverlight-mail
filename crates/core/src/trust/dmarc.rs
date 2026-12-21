//! The sender check a message's original is trusted on (#215): DMARC, as
//! the account's own mail server recorded it in its `Authentication-Results`
//! headers (RFC 8601). Only its verdict counts, never what the hops before
//! it wrote: anyone could have written those.
//!
//! A header is the server's when its authserv-id (its first word) is in the
//! server's domain (`provider`), which a known provider deletes from
//! incoming mail before adding its own. Fastmail, checked 2026-12-20, writes
//! several headers (`phl-mx-06.messagingengine.com`, ...) with DMARC in one
//! of them, and removed forged `messagingengine.com` ones on delivery.

use super::provider::in_domain;

/// What the account's mail server says about DMARC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dmarc {
    /// `dmarc=pass` for this From domain (`header.from`), lowercased.
    Pass { domain: String },
    /// `dmarc=pass` with no single `header.from`: which domain passed isn't said.
    PassUnnamed,
    /// Any other result: `fail`, `none`, `temperror`, `permerror`.
    Result(String),
    /// The server wrote no DMARC result, more than one, or one that doesn't
    /// parse.
    Missing,
    /// The account's server isn't one whose headers can be told from a
    /// sender's (`provider`): nothing it may have written is read.
    UnknownServer,
}

impl Dmarc {
    /// Read a message's `Authentication-Results` values, in message order,
    /// as the mail server in `provider`'s domain wrote them; `None`: an
    /// unknown server.
    ///
    /// Only the run of headers at the top that start with its name as it
    /// writes it (`own_header`) is read: on delivery it adds them above
    /// everything else, after deleting those in its name. Reading stops at
    /// the first other one, whoever's it claims to be: a sender's spelled
    /// to slip past that deletion (Fastmail keeps
    /// `mx.messagingengine.com(c); ...`, checked 2026-12-20) is below it.
    pub fn read(headers: &[String], provider: Option<&str>) -> Self {
        let Some(provider) = provider else {
            return Self::UnknownServer;
        };
        let mut results = Vec::new();
        for header in headers.iter().take_while(|h| own_header(h, provider)) {
            // Its own, yet it doesn't parse: its verdict can't be read.
            let Some(statements) = statements(header) else {
                return Self::Missing;
            };
            results.extend(statements.iter().skip(1).filter_map(|s| dmarc_result(s)));
        }
        match results.as_slice() {
            [one] => one.clone(),
            _ => Self::Missing,
        }
    }

    /// Whether this is a pass for the domain of `sender`, an address: the
    /// only verdict that vouches for it.
    pub(crate) fn passes_for(&self, sender: &str) -> bool {
        let Some((_, domain)) = sender.trim().rsplit_once('@') else {
            return false;
        };
        matches!(self, Self::Pass { domain: passed } if *passed == domain.to_lowercase())
    }
}

/// Whether `value` starts with a host in `provider`'s domain spelled as a
/// server writes it: lowercase letters, digits, `.` and `-`, no trailing
/// dot, then a space or the `;`. Any other spelling (a comment or quotes
/// around it, capitals) may be one the server's deletion missed.
fn own_header(value: &str, provider: &str) -> bool {
    let value = value.trim_start();
    let end = value
        .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(value.len());
    let (id, rest) = value.split_at(end);
    let ends_well = rest.starts_with(';') || rest.starts_with([' ', '\t', '\r', '\n']);
    ends_well && !id.ends_with('.') && in_domain(id, provider)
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
