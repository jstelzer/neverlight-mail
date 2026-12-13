//! Email addresses as people type and read them: `Name <addr>` lists.
//!
//! `parse_address_list` reads what a To field holds, including what a reply
//! copies from a displayed sender. `format_address` writes the display form,
//! quoting names that would otherwise not parse back.

/// One recipient: an address with an optional display name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Recipient {
    pub name: Option<String>,
    pub email: String,
}

impl Recipient {
    pub(crate) fn new(email: impl Into<String>) -> Self {
        Recipient {
            name: None,
            email: email.into(),
        }
    }
}

/// The display form of an address: `email`, or `Name <email>`, with the name
/// quoted when it holds a character that separates or delimits addresses.
pub(crate) fn format_address(name: Option<&str>, email: &str) -> String {
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
        return email.to_string();
    };
    if name.contains([',', ';', '<', '>', '"', '@', ':']) {
        let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\" <{email}>")
    } else {
        format!("{name} <{email}>")
    }
}

/// Parse a comma- or semicolon-separated address list.
///
/// Accepts `addr`, `Name <addr>`, `"Name, Inc" <addr>`, and an unquoted name
/// with a comma (`Name, Inc <addr>`): a piece with no address joins the next
/// one. Empty entries are skipped. Fails on an entry without a usable address.
pub(crate) fn parse_address_list(input: &str) -> Result<Vec<Recipient>, String> {
    let mut recipients = Vec::new();
    let mut pending = String::new();
    for piece in split_outside_quotes(input) {
        if piece.trim().is_empty() {
            continue;
        }
        if !pending.is_empty() {
            pending.push(',');
        }
        pending.push_str(&piece);
        if pending.contains('@') {
            recipients.push(parse_one(&pending)?);
            pending.clear();
        }
    }
    if !pending.trim().is_empty() {
        return Err(format!("No email address in \"{}\"", pending.trim()));
    }
    Ok(recipients)
}

/// An address list still being typed, as in a draft: what
/// `parse_address_list` accepts parses the same; otherwise each entry that
/// parses is kept as parsed, and each that doesn't yet (`jo`, `bob@`) is kept
/// as typed, as its address.
pub(crate) fn parse_unfinished_address_list(input: &str) -> Vec<Recipient> {
    if let Ok(list) = parse_address_list(input) {
        return list;
    }
    split_outside_quotes(input)
        .iter()
        .map(|piece| piece.trim())
        .filter(|piece| !piece.is_empty())
        .map(|piece| parse_one(piece).unwrap_or_else(|_| Recipient::new(piece)))
        .collect()
}

/// Split on `,` and `;` outside double quotes and angle brackets.
fn split_outside_quotes(input: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut start = 0;
    for at in separators(input) {
        pieces.push(input[start..at].to_owned());
        start = at + 1;
    }
    pieces.push(input[start..].to_owned());
    pieces
}

/// Where the entry being typed starts: just past the last `,` or `;`
/// outside double quotes and angle brackets, else 0.
pub(crate) fn last_entry_start(input: &str) -> usize {
    separators(input).last().map_or(0, |at| at + 1)
}

/// The byte offsets of the `,` and `;` that separate entries: not inside
/// double quotes (a `\` escapes the next character there) or angle brackets.
fn separators(input: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut in_quotes = false;
    let mut in_angle = false;
    let mut escaped = false;
    for (at, c) in input.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            '<' if !in_quotes => in_angle = true,
            '>' if !in_quotes => in_angle = false,
            ',' | ';' if !in_quotes && !in_angle => found.push(at),
            _ => {}
        }
    }
    found
}

fn parse_one(entry: &str) -> Result<Recipient, String> {
    let entry = entry.trim();
    let (name, email) = match (entry.rfind('<'), entry.rfind('>')) {
        (Some(open), Some(close)) if open < close => {
            (unquote(&entry[..open]), entry[open + 1..close].trim())
        }
        (None, None) => (None, entry),
        _ => return Err(format!("Unbalanced <> in \"{entry}\"")),
    };
    if !is_plausible_email(email) {
        return Err(format!("Not an email address: \"{email}\""));
    }
    Ok(Recipient {
        name,
        email: email.to_string(),
    })
}

/// A display name with surrounding quotes and escapes removed; `None` if empty.
fn unquote(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let name = match raw.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        Some(inner) => {
            let mut out = String::with_capacity(inner.len());
            let mut chars = inner.chars();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => out.extend(chars.next()),
                    _ => out.push(c),
                }
            }
            out
        }
        None => raw.to_string(),
    };
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// One `@`, something on each side, no whitespace or delimiters. Not a full
/// RFC 5322 check; the server has the final word.
fn is_plausible_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && !email
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '<' | '>' | ',' | ';' | '"'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str, email: &str) -> Recipient {
        Recipient {
            name: Some(name.into()),
            email: email.into(),
        }
    }

    #[test]
    fn bare_and_named_addresses() {
        assert_eq!(
            parse_address_list("bob@example.com, Jason Stelzer <me@example.com>").unwrap(),
            [
                Recipient::new("bob@example.com"),
                named("Jason Stelzer", "me@example.com")
            ]
        );
    }

    #[test]
    fn quoted_names_keep_commas_and_escapes() {
        assert_eq!(
            parse_address_list(
                r#""Blizzard Entertainment, Inc" <noreply@b.com>; "A \"B\"" <a@b.com>"#
            )
            .unwrap(),
            [
                named("Blizzard Entertainment, Inc", "noreply@b.com"),
                named(r#"A "B""#, "a@b.com"),
            ]
        );
    }

    #[test]
    fn unquoted_name_with_a_comma_joins_its_address() {
        assert_eq!(
            parse_address_list("Blizzard Entertainment, Inc <noreply@b.com>, x@y.com").unwrap(),
            [
                named("Blizzard Entertainment, Inc", "noreply@b.com"),
                Recipient::new("x@y.com"),
            ]
        );
    }

    #[test]
    fn empty_entries_are_skipped() {
        assert_eq!(
            parse_address_list(" , a@b.com,, ").unwrap(),
            [Recipient::new("a@b.com")]
        );
        assert_eq!(parse_address_list("").unwrap(), []);
    }

    #[test]
    fn entries_without_an_address_fail() {
        assert!(parse_address_list("Just A Name").is_err());
        assert!(parse_address_list("a@b.com, Trailing Name").is_err());
        assert!(parse_address_list("Name <not an address>").is_err());
        assert!(parse_address_list("Name <a@b.com").is_err());
        assert!(parse_address_list("a@@b.com").is_err());
    }

    #[test]
    fn an_unfinished_list_keeps_what_parses_and_the_rest_as_typed() {
        assert_eq!(
            parse_unfinished_address_list("Name, Inc <a@example.com>"),
            vec![named("Name, Inc", "a@example.com")],
            "a list that parses whole parses the same"
        );
        assert_eq!(
            parse_unfinished_address_list("Bob <bob@example.com>, jo,, bob@"),
            vec![
                named("Bob", "bob@example.com"),
                Recipient::new("jo"),
                Recipient::new("bob@"),
            ]
        );
        assert!(parse_unfinished_address_list(" , ").is_empty());
    }

    #[test]
    fn display_form_quotes_only_when_needed_and_parses_back() {
        assert_eq!(format_address(None, "a@b.com"), "a@b.com");
        assert_eq!(format_address(Some("  "), "a@b.com"), "a@b.com");
        assert_eq!(format_address(Some("Alice"), "a@b.com"), "Alice <a@b.com>");
        for name in [
            "Blizzard Entertainment, Inc",
            r#"Say "hi""#,
            "x@y",
            r"back\slash",
        ] {
            let shown = format_address(Some(name), "a@b.com");
            assert_eq!(
                parse_address_list(&shown).unwrap(),
                [named(name, "a@b.com")]
            );
        }
    }
}
