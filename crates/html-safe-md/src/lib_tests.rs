//! Tests for the crate's public API and the pipeline behind it.

use super::*;

// ── sanitize_html ───────────────────────────────────────────

#[test]
fn strips_script_and_style() {
    let html = r#"
        <style>.foo { color: red; }</style>
        <script>alert('xss')</script>
        <p>Safe content</p>
    "#;
    let result = sanitize_html(html);
    assert!(result.contains("Safe content"));
    assert!(!result.contains("color: red"));
    assert!(!result.contains("alert"));
}

#[test]
fn strips_tracking_pixels() {
    let html =
        r#"<p>Real content</p><img src="https://track.example.com/open.gif" width="1" height="1">"#;
    let result = sanitize_html(html);
    assert!(result.contains("Real content"));
    assert!(!result.contains("track.example.com"));
}

#[test]
fn strips_layout_tables() {
    let html = r#"
        <table><tr><td>
            <p>Actual message</p>
        </td></tr></table>
    "#;
    let result = sanitize_html(html);
    assert!(result.contains("Actual message"));
    assert!(!result.contains("|"));
}

#[test]
fn table_row_cells_share_a_line() {
    let html = r#"
        <table>
          <tr><td>Subtotal</td><td>$59.85</td></tr>
          <tr><td>Tax (6%)</td><td>$3.59</td></tr>
        </table>
    "#;
    let result = sanitize_html(html);
    let lines: Vec<&str> = result
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    // `\$`: htmd escapes markdown specials; every renderer shows `$`.
    assert_eq!(lines, [r"Subtotal \$59.85", r"Tax (6%) \$3.59"]);
}

const TRACKER: &str = "https://dxJkJ404.na2.hubspotlinks.com/Ctc/W7+113/dxJkJ404/VX2LpH4s3H9jN5h6kz_8VDrZW5QKV2t5Y3Sn5N22w0_M3lcr6W6N1vHY6lZ3kLW90tK";

#[test]
fn long_bare_urls_show_their_domain() {
    let plain =
        format!("Open the quickstart\n({TRACKER} )\n\nVisit https://example.com/shop today.\n");
    let md = render_email(Some(&plain), None);
    assert!(
        md.contains(&format!("([dxJkJ404.na2.hubspotlinks.com/…]({TRACKER}) )")),
        "{md}"
    );
    assert!(md.contains("Visit https://example.com/shop today."), "{md}");
}

#[test]
fn url_punctuation_and_parens() {
    let md = shorten_bare_urls(&format!("See {TRACKER}. Or (<{TRACKER}>)."));
    assert_eq!(
        md,
        format!(
            "See [dxJkJ404.na2.hubspotlinks.com/…]({TRACKER}). Or ([dxJkJ404.na2.hubspotlinks.com/…]({TRACKER}))."
        )
    );
    let wiki = "https://en.wikipedia.org/wiki/Shell_cordovan_(leather)_and_more_words_here";
    assert_eq!(
        shorten_bare_urls(wiki),
        "[en.wikipedia.org/…](https://en.wikipedia.org/wiki/Shell_cordovan_%28leather%29_and_more_words_here)"
    );
}

#[test]
fn existing_links_keep_their_targets_and_lose_url_text() {
    let md = shorten_bare_urls(&format!("[Docs]({TRACKER}) and [{TRACKER}]({TRACKER})"));
    assert_eq!(
        md,
        format!("[Docs]({TRACKER}) and [dxJkJ404.na2.hubspotlinks.com/…]({TRACKER})")
    );
}

#[test]
fn long_html_links_keep_their_targets() {
    let url = format!("https://click.example.com/track?{}", "x".repeat(400));
    let html = format!(r#"<p>Read <a href="{url}">the report</a> today.</p>"#);
    let md = sanitize_html(&html);
    assert!(md.contains(&format!("[the report]({url})")), "{md}");
}

#[test]
fn fenced_code_is_untouched() {
    let md = format!("```\ncurl {TRACKER}\n```\n");
    assert_eq!(shorten_bare_urls(&md), md);
}

#[test]
fn short_paragraph_cells_share_a_line() {
    let html = r#"<table><tr>
        <td><p style="x">Subtotal</p></td>
        <td><p style="x">$59.85</p></td>
    </tr></table>"#;
    let result = sanitize_html(html);
    assert_eq!(result.trim(), r"Subtotal \$59.85");
}

#[test]
fn long_layout_cells_keep_their_paragraphs() {
    let body = "Words that make a real paragraph of newsletter text. ".repeat(4);
    let html = format!("<table><tr><td><p>{body}</p><p>Second paragraph.</p></td></tr></table>");
    let result = sanitize_html(&html);
    assert!(result.contains("\n\nSecond paragraph."), "{result:?}");
}

#[test]
fn nested_blocks_add_one_break_not_one_per_tag() {
    let html = "<div><div><div><table><tr><td>First</td></tr></table></div></div></div>\
                <div><div><p>Second</p></div></div>";
    let result = sanitize_html(html);
    assert!(result.contains("First"), "{result:?}");
    let between = &result[result.find("First").unwrap()..result.find("Second").unwrap()];
    assert!(
        between.matches('\n').count() <= 2,
        "stacked breaks between blocks: {between:?}"
    );
}

#[test]
fn spacer_cells_do_not_add_breaks() {
    let html = "<div>Top</div><table><tr><td>&nbsp;</td></tr></table><div>Bottom</div>";
    let result = sanitize_html(html);
    let between = &result[result.find("Top").unwrap()..result.find("Bottom").unwrap()];
    assert!(between.matches('\n').count() <= 2, "{between:?}");
}

#[test]
fn source_indentation_is_dropped_but_lists_keep_theirs() {
    let html = "<div>   Indented text</div><ul><li>One<ul><li>Nested</li></ul></li></ul>";
    let result = sanitize_html(html);
    assert!(
        result.lines().any(|l| l.trim_end() == "Indented text"),
        "{result:?}"
    );
    assert!(
        result
            .lines()
            .any(|l| l.starts_with(' ') && l.trim_start().starts_with("* Nested")),
        "{result:?}"
    );
}

#[test]
fn preserves_links() {
    let html = r#"<p>Click <a href="https://example.com">here</a></p>"#;
    let result = sanitize_html(html);
    assert!(result.contains("https://example.com"));
    assert!(result.contains("here"));
}

#[test]
fn preserves_formatting() {
    let html = "<p>This is <strong>bold</strong> and <em>italic</em></p>";
    let result = sanitize_html(html);
    assert!(result.contains("**bold**") || result.contains("__bold__"));
    assert!(result.contains("*italic*") || result.contains("_italic_"));
}

#[test]
fn preserves_lists() {
    let html = "<ul><li>one</li><li>two</li><li>three</li></ul>";
    let result = sanitize_html(html);
    assert!(result.contains("one"));
    assert!(result.contains("two"));
    assert!(result.contains("three"));
}

#[test]
fn preserves_blockquotes() {
    let html = "<blockquote><p>Quoted text</p></blockquote>";
    let result = sanitize_html(html);
    assert!(result.contains("Quoted text"));
}

#[test]
fn strips_forms() {
    let html =
        r#"<form action="/phish"><input type="text"><button>Submit</button></form><p>Content</p>"#;
    let result = sanitize_html(html);
    assert!(result.contains("Content"));
    assert!(!result.contains("<form"));
    assert!(!result.contains("<input"));
}

#[test]
fn strips_iframes() {
    let html = r#"<iframe src="https://evil.com"></iframe><p>Content</p>"#;
    let result = sanitize_html(html);
    assert!(result.contains("Content"));
    assert!(!result.contains("evil.com"));
}

#[test]
fn truncates_huge_input() {
    let huge = "<p>".to_string() + &"x".repeat(DEFAULT_MAX_HTML_BYTES + 1000) + "</p>";
    let result = sanitize_html(&huge);
    assert!(result.len() <= DEFAULT_MAX_MD_CHARS);
}

#[test]
fn empty_html_produces_empty_output() {
    let result = sanitize_html("");
    assert!(result.trim().is_empty());
}

// ── sanitize_html_with (custom config) ──────────────────────

#[test]
fn custom_config_extra_tags() {
    let mut config = Config::default();
    config.extra_tags.insert("img".to_string());
    let html = r#"<p>Text</p><img alt="photo">"#;
    let result = sanitize_html_with(html, &config);
    assert!(result.contains("Text"));
}

#[test]
fn custom_config_smaller_limits() {
    let config = Config {
        max_html_bytes: 100,
        max_md_chars: 50,
        extra_tags: HashSet::new(),
    };
    let html = "<p>".to_string() + &"word ".repeat(200) + "</p>";
    let result = sanitize_html_with(&html, &config);
    assert!(result.len() <= 50);
}

// ── render_email ────────────────────────────────────────────

#[test]
fn prefers_real_plain_text() {
    let plain =
        "Hey,\n\nThis is a real email body with enough content to pass the junk filter.\n\nCheers";
    let html = "<p>HTML version</p>";
    let result = render_email(Some(plain), Some(html));
    assert_eq!(result, plain);
}

#[test]
fn skips_junk_plain_for_html() {
    let junk = "View online";
    let html = "<p>This is the <strong>real</strong> email content right here.</p>";
    let result = render_email(Some(junk), Some(html));
    assert_ne!(result, junk);
    assert!(result.contains("real"));
}

#[test]
fn shows_junk_plain_when_no_html() {
    let junk = "View online";
    let result = render_email(Some(junk), None);
    assert_eq!(result, junk);
}

#[test]
fn no_content_fallback() {
    assert_eq!(render_email(None, None), "[No displayable content]");
}

#[test]
fn html_only_sanitizes() {
    let html = r#"<style>evil</style><p>Good <strong>content</strong></p><img src="tracker.gif">"#;
    let result = render_email(None, Some(html));
    assert!(result.contains("Good"));
    assert!(result.contains("**content**") || result.contains("__content__"));
    assert!(!result.contains("evil"));
    assert!(!result.contains("tracker"));
}

// ── render_email_plain ──────────────────────────────────────

#[test]
fn plain_text_output_prefers_plain() {
    let result = render_email_plain(Some("Hello, world"), Some("<p>Hello, world</p>"));
    assert_eq!(result, "Hello, world");
}

#[test]
fn plain_text_falls_back_to_html() {
    let result = render_email_plain(None, Some("<p>Hello</p>"));
    assert!(!result.is_empty());
    assert!(result.contains("Hello"));
    assert!(!result.contains("<p>"));
}

#[test]
fn plain_text_skips_a_stub_plain_part_for_the_html() {
    // A newsletter's "view in browser" plain part (#233).
    let result = render_email_plain(
        Some("View this email in your browser"),
        Some("<p>The spring motorcycle insurance renewal is due.</p>"),
    );
    assert!(result.contains("motorcycle insurance"), "{result}");
    assert!(!result.contains("View this email"), "{result}");
}

#[test]
fn plain_text_keeps_a_short_plain_part_with_no_html() {
    assert_eq!(render_email_plain(Some("ok, thanks"), None), "ok, thanks");
}

#[test]
fn plain_text_no_content() {
    assert_eq!(render_email_plain(None, None), "[No displayable content]");
}

// ── markdown in text ────────────────────────────────────────

#[test]
fn text_that_looks_like_markdown_stays_text() {
    // Escaped, so a renderer can't turn an email's text into a list,
    // emphasis or a link.
    let md = sanitize_html("<p>- not a list</p><p>1. not ordered</p><p>*not em* [x](y)</p>");
    assert_eq!(
        md,
        r"\- not a list

1\. not ordered

\*not em\* \[x\](y)"
    );
}

#[test]
fn short_bare_urls_lose_markdown_escapes() {
    // htmd escapes `&` in text; a bare URL must stay the URL.
    let md = sanitize_html("<p>Visit https://example.com/a_b?x=1&amp;y=2 now</p>");
    assert_eq!(md, "Visit https://example.com/a_b?x=1&y=2 now");
}

// ── Limits fall on char boundaries (#31) ────────────────────

#[test]
fn input_limit_inside_a_multibyte_char_cuts_before_it() {
    // "<p>" is 3 bytes; a limit of 4 lands inside "é" (bytes 3..5).
    let config = Config {
        max_html_bytes: 4,
        ..Config::default()
    };
    assert_eq!(sanitize_html_with("<p>é</p>", &config).trim(), "");
}

#[test]
fn output_limit_counts_chars() {
    let config = Config {
        max_md_chars: 3,
        ..Config::default()
    };
    assert_eq!(sanitize_html_with("<p>éèêë</p>", &config), "éèê");
}

// ── link schemes ────────────────────────────────────────────

/// A message's links go to the web or to mail, as the original view's
/// (the helpers' LINK_SCHEMES): a click on any other scheme hands it to
/// whatever the system opens it with, an SMB mount (which connects to the
/// sender's host), a local file, another app. Plain text and HTML alike.
#[test]
fn a_message_links_only_to_the_web_and_mail() {
    let plain = "Pay at <smb://files.example/share>, or see [the invoice](file:///etc/hosts) \
                 and [the portal](ms-word:ofe|u|https://docs.example/x.docx). \
                 Or [the shop](https://shop.example/) and <mailto:a@example.com>.";
    let html = r#"<p><a href="ssh://h.example">Log in</a> <a href="ftp://f.example/x">a file</a>
        <a href="https://shop.example/">the shop</a> <a href="mailto:a@example.com">mail</a></p>"#;
    for md in [
        render_email(Some(plain), None),
        render_email(None, Some(html)),
    ] {
        for scheme in ["smb:", "file:", "ms-word:", "ssh:", "ftp:"] {
            assert!(
                !md.contains(&format!("]({scheme}")) && !md.contains(&format!("<{scheme}")),
                "a {scheme} link survives:\n{md}"
            );
        }
        assert!(md.contains("](https://shop.example/)"), "{md}");
        assert!(md.contains("mailto:a@example.com"), "{md}");
    }
}

/// #287: a link around whole blocks (a promo tile: an image and a div of a
/// heading and a paragraph) kept the blocks' breaks in its text, written as
/// `&#10;`, with stray spaces at the end.
#[test]
fn a_link_around_blocks_has_its_text_on_one_line() {
    let html = r#"<a href="https://shop.example/whats-new">
  <img src="https://shop.example/tile.png">
  <div><h1>See what's new.</h1><p>Check out the latest accessories.</p></div>
</a>"#;
    let result = sanitize_html(html);
    assert!(
        result.contains(
            "[See what's new. Check out the latest accessories.](https://shop.example/whats-new)"
        ),
        "{result:?}"
    );
}
