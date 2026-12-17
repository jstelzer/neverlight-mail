//! A server draft's fields as the editors keep them, for [`super::import`]:
//! its text, and its recipients as typed.

use serde_json::Value;

use crate::engine::address::{format_address, parse_unfinished_address_list};

/// A draft's text from its `textBody` parts, with LF line endings as the
/// editors keep them. Servers differ: Stalwart and Cyrus give back what was
/// sent, James converts it to CRLF, as a message on the wire has it.
pub(super) fn draft_body(email: &Value) -> String {
    email["textBody"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| part["partId"].as_str())
        .filter_map(|part_id| email["bodyValues"][part_id]["value"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
        .replace("\r\n", "\n")
}

/// A JMAP address list in the form people type: `Name <addr>, addr`.
/// A draft's recipients as the user typed them. The server's parsed list
/// (`to`, `cc`) has names decoded, but servers differ on an entry that isn't
/// an address yet (`jo`): Stalwart keeps it, Cyrus drops it. So go by the
/// raw header, in its order, taking each entry the server parsed from its
/// parsed list and keeping the rest as typed.
pub(super) fn draft_recipients(parsed: &Value, raw: Option<&str>) -> String {
    let parsed: Vec<(Option<&str>, &str)> = parsed
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| Some((a["name"].as_str(), a["email"].as_str()?)))
        .collect();
    let unfolded = raw.unwrap_or_default().replace(['\r', '\n'], " ");
    let mut taken = vec![false; parsed.len()];
    let mut out = Vec::new();
    for typed in parse_unfinished_address_list(&unfolded) {
        // Stalwart writes an unfinished entry as `<jo>`.
        let email = typed.email.trim_start_matches('<').trim_end_matches('>');
        let found = parsed
            .iter()
            .enumerate()
            .position(|(i, (_, parsed))| !taken[i] && parsed.eq_ignore_ascii_case(email));
        match found {
            Some(i) => {
                taken[i] = true;
                out.push(format_address(parsed[i].0, parsed[i].1));
            }
            None => out.push(format_address(typed.name.as_deref(), email)),
        }
    }
    // Anything parsed that the raw header didn't yield (no raw header).
    for (i, (name, email)) in parsed.iter().enumerate() {
        if !taken[i] {
            out.push(format_address(*name, email));
        }
    }
    out.join(", ")
}
