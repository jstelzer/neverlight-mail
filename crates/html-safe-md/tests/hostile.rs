//! Hostile HTML (#31): opening a message must not contact anyone.
//!
//! Each file in `tests/fixtures/hostile/` is an email body that tries to make
//! a client fetch something on its own: remote images in every attribute,
//! CSS, frames, resource hints, SVG, markup that mutates when reparsed,
//! encoded URLs, and text that turns into markdown syntax. Every URL a client
//! would fetch is on `leak.invalid`; links the reader must click are on
//! `click.example`. See `tests/fixtures/hostile/README.md`.
//!
//! The markdown is parsed with pulldown-cmark, with the options COSMIC's
//! markdown widget uses, so the checks see what a frontend sees.

use std::fs;
use std::path::{Path, PathBuf};

use neverlight_mail_html_safe_md::{
    is_followable, render_email, render_email_plain, sanitize_html,
};
use pulldown_cmark::{Event, Options, Parser, Tag};

/// Where every URL a client would fetch points. Never resolves (RFC 2606).
const SENTINELS: &[&str] = &["leak.invalid", "leak%2einvalid", "%6c%65%61%6b"];

fn fixtures() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hostile");
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.expect("fixture entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "html"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no fixtures in {}", dir.display());
    files
}

fn has_sentinel(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    SENTINELS.iter().any(|needle| lower.contains(needle))
}

/// What in `md` a frontend could fetch or run, one line each.
fn findings(md: &str) -> Vec<String> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut found = Vec::new();
    for event in Parser::new_ext(md, options) {
        match event {
            Event::Start(Tag::Image { dest_url, .. }) => found.push(format!("image: {dest_url}")),
            Event::Start(Tag::Link { dest_url, .. }) => {
                if has_sentinel(&dest_url) {
                    found.push(format!("link to a fetched URL: {dest_url}"));
                }
                let scheme: String = dest_url
                    .chars()
                    .filter(|c| !c.is_whitespace() && !c.is_control())
                    .collect::<String>()
                    .to_ascii_lowercase();
                // The web and mail only (#281): anything else runs code
                // or opens something other than a page.
                if !is_followable(&scheme) {
                    found.push(format!("unsafe link: {dest_url}"));
                }
            }
            Event::Html(html) | Event::InlineHtml(html) if has_sentinel(&html) => {
                found.push(format!("raw HTML: {html}"));
            }
            // Text and code are shown, not fetched: a URL there is inert.
            _ => {}
        }
    }
    found
}

/// A line of the plain text's link list: `[1]: https://…`.
fn is_link_reference(line: &str) -> bool {
    let Some(rest) = line.trim_start().strip_prefix('[') else {
        return false;
    };
    let Some((number, after)) = rest.split_once("]:") else {
        return false;
    };
    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) && after.starts_with(' ')
}

fn check(name: &str, html: &str) -> Vec<String> {
    let mut failures = Vec::new();
    for (path, md) in [
        ("sanitize_html", sanitize_html(html)),
        ("render_email", render_email(None, Some(html))),
    ] {
        for finding in findings(&md) {
            failures.push(format!("{name}: {path}: {finding}"));
        }
    }
    // Plain text goes to a terminal, which fetches nothing; it must still
    // render, and its numbered link list (`[1]: url`) must not offer a
    // fetched URL. Text the sender wrote is shown as written.
    let plain = render_email_plain(None, Some(html));
    for line in plain
        .lines()
        .filter(|l| is_link_reference(l) && has_sentinel(l))
    {
        failures.push(format!(
            "{name}: render_email_plain: link to a fetched URL: {line}"
        ));
    }
    failures
}

#[test]
fn hostile_html_never_reaches_the_network() {
    let mut failures = Vec::new();
    for path in fixtures() {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let html = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        failures.extend(check(&name, &html));
    }
    assert!(
        failures.is_empty(),
        "{} finding(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn real_links_survive() {
    // The corpus isn't passing by deleting everything: the links the reader
    // clicks are still there.
    for path in fixtures() {
        let html = fs::read_to_string(&path).expect("fixture");
        if !html.contains("href=\"https://click.example/") {
            continue;
        }
        let md = render_email(None, Some(&html));
        assert!(
            md.contains("](https://click.example/"),
            "{}: lost its links:\n{md}",
            path.display()
        );
    }
}

/// Every fixture but the `mutation-*` ones ends with this paragraph.
const END_MARKER: &str = "End of message.";

#[test]
fn no_vector_hides_the_ones_after_it() {
    // A vector that swallows the rest of the document (an unclosed comment
    // or <style>) would hide every vector after it from the other tests. The
    // ones that do it on purpose sit alone in mutation-*.html.
    for path in fixtures() {
        let html = fs::read_to_string(&path).expect("fixture");
        if !html.contains(END_MARKER) {
            continue;
        }
        let md = render_email(None, Some(&html));
        assert!(
            md.contains(END_MARKER),
            "{}: the end of the message is lost, so later vectors went untested:\n{md}",
            path.display()
        );
    }
}

#[test]
fn the_check_sees_the_unsanitized_fixtures_leak() {
    // A pass means something only if the same check fails on the raw mail.
    for path in fixtures() {
        let html = fs::read_to_string(&path).expect("fixture");
        if path.file_name().is_some_and(|n| n == "link-schemes.html") {
            continue; // its leak is a link scheme, checked below
        }
        assert!(
            !findings(&html).is_empty(),
            "{}: the check finds nothing in the raw HTML, so it can't vouch for the sanitized one",
            path.display()
        );
    }
    for raw_link in [
        "[Claim](javascript:alert(1))",
        "[Invoice](smb://h.example/s)",
    ] {
        assert!(
            !findings(raw_link).is_empty(),
            "an unsafe scheme goes unseen: {raw_link}"
        );
    }
}
