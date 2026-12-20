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
    /// Read a message's `Authentication-Results` values (in any order) as
    /// the mail server in `provider`'s domain wrote them; `None`: an
    /// unknown server.
    pub fn read(headers: &[String], provider: Option<&str>) -> Self {
        let Some(provider) = provider else {
            return Self::UnknownServer;
        };
        let mut results = Vec::new();
        for header in headers {
            match statements(header) {
                Some(statements) => {
                    let Some(id) = statements.first().and_then(|s| s.first()) else {
                        continue;
                    };
                    if in_domain(id, provider) {
                        results.extend(statements.iter().skip(1).filter_map(|s| dmarc_result(s)));
                    }
                }
                // One that claims the server's name but doesn't parse: its
                // verdict can't be read, so there's none.
                None if in_domain(first_word(header), provider) => return Self::Missing,
                None => {}
            }
        }
        match results.as_slice() {
            [one] => one.clone(),
            _ => Self::Missing,
        }
    }
}

/// The value's first word, read without its grammar: for a header that
/// doesn't parse.
fn first_word(value: &str) -> &str {
    value
        .split(';')
        .next()
        .unwrap_or("")
        .split_whitespace()
        .next()
        .unwrap_or("")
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
