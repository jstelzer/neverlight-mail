use super::*;
use crate::{render_email, render_email_plain, sanitize_html};

/// An order mail's shape (#288): the order number for wide screens, and a
/// mobile copy a stylesheet shows on small ones, hidden inline.
const ORDER: &str = r#"<table><tr><td>
<span class="desktop" style="float: right;">Order Number: <a href="https://shop.example/orders">W123</a></span>
<span class="mobile" style="font-size: 16px; display: none;">Order Number: <br> <a href="https://shop.example/orders">W123</a></span>
</td></tr></table>
<p>Your order is on its way.</p>"#;

#[test]
fn a_hidden_copy_is_not_shown() {
    let md = sanitize_html(ORDER);
    assert_eq!(md.matches("W123").count(), 1, "{md}");
    assert!(md.contains("on its way"), "{md}");
}

#[test]
fn both_renders_drop_it() {
    let md = render_email(None, Some(ORDER));
    assert_eq!(md.matches("W123").count(), 1, "{md}");
    let plain = render_email_plain(None, Some(ORDER));
    assert_eq!(plain.matches("W123").count(), 1, "{plain}");
}

#[test]
fn a_preheader_is_not_shown() {
    let html = r#"<div style="display:none;max-height:0;overflow:hidden">Save 20% this week only</div>
<h1>Spring catalog</h1><p>New arrivals inside.</p>"#;
    let md = sanitize_html(html);
    assert!(!md.contains("Save 20%"), "{md}");
    assert!(md.contains("Spring catalog"), "{md}");
}

#[test]
fn the_hidden_attribute_hides() {
    let md = sanitize_html("<p hidden>secret</p><p>shown</p>");
    assert!(!md.contains("secret"), "{md}");
    assert!(md.contains("shown"), "{md}");
}

/// The parser, not a tokenizer, decides where a hidden element ends: an
/// unclosed paragraph, cell or item ends where the next one starts.
#[test]
fn an_implied_end_keeps_what_follows() {
    let cases = [
        r#"<div><p style="display:none">hidden<p>shown</div><p>after</p>"#,
        r#"<table><tr><td style="display:none">hidden<td>shown</table><p>after</p>"#,
        r#"<ul><li style="display:none">hidden<li>shown</ul><p>after</p>"#,
    ];
    for html in cases {
        let md = sanitize_html(html);
        assert!(!md.contains("hidden"), "{html} -> {md}");
        assert!(md.contains("shown"), "{html} -> {md}");
        assert!(md.contains("after"), "{html} -> {md}");
    }
}

#[test]
fn misnested_tags_keep_what_follows() {
    let md = sanitize_html(r#"<span style="display:none">a <b>b</span> c</b> d"#);
    assert!(
        !md.contains('a') && md.contains('c') && md.contains('d'),
        "{md}"
    );
}

/// A message a stylesheet reveals entirely would be blank: shown whole.
#[test]
fn all_hidden_shows_everything() {
    let md = sanitize_html(r#"<div style="display:none"><p>The whole message.</p></div>"#);
    assert!(md.contains("The whole message."), "{md}");
}

#[test]
fn visibility_and_sizes_stay() {
    let html = r#"<p style="visibility:hidden">kept one</p><p style="font-size:0;max-height:0">kept two</p>"#;
    let md = sanitize_html(html);
    assert!(md.contains("kept one") && md.contains("kept two"), "{md}");
}

#[test]
fn hides_reads_the_cascade() {
    assert!(hides("display:none"));
    assert!(hides(" DISPLAY : None "));
    assert!(hides("color: red; display: none !important"));
    assert!(hides("display:none!important; display:block"));
    assert!(!hides("display:none; display:block"));
    assert!(!hides("display: block"));
    assert!(!hides("mso-hide: all"));
    assert!(!hides("max-display: none"));
}

/// HTML with no hiding in it passes through untouched.
#[test]
fn nothing_hidden_is_unchanged() {
    let html = "<p>Plain <b>mail</b></p>";
    assert_eq!(drop_hidden(html, &Config::default()), html);
}

/// The first parse copies a misnested formatting element per block it
/// reopens in; its long style must not be written out with every copy.
#[test]
fn copied_styles_stay_small() {
    let style = format!("color: red; {}", "x".repeat(50_000));
    let html = format!(r#"<b style="{style}">{}</b>"#, "<p>para".repeat(200));
    let parsed = parse(&html, &Config::default());
    assert!(parsed.len() < 20_000, "{} bytes", parsed.len());
    let hidden = format!(r#"<b style="display:none; {style}">x</b><p>shown</p>"#);
    assert_eq!(
        parse(&hidden, &Config::default()),
        r#"<b style="display:none">x</b><p>shown</p>"#
    );
}
