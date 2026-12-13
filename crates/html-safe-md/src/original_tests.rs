use super::*;

fn ready(html: &str) -> String {
    prepare_original(html).expect("prepared")
}

#[test]
fn everything_but_links_and_noscript_is_passed_through_as_sent() {
    let html = concat!(
        "<!DOCTYPE html><html><HEAD><meta charset=utf-8><!-- a comment -->",
        "<style>@media (max-width:600px){.x{color:red}}</style></HEAD>",
        "<body bgcolor=#fff><table background='https://t.example/bg.png'>",
        "<tr><td style=\"font: 12px 'Helvetica'\">A &amp; B &nbsp;</td></tr></table>",
        "<img src=cid:logo@x alt=\"a > b\"><a href=https://shop.example/?a=1&b=2>Shop</a>",
        "<svg width=10><image href=https://t.example/s.png /></svg><p>unclosed",
    );
    assert_eq!(ready(html), html);
}

#[test]
fn every_resource_hint_is_removed() {
    for rel in [
        "preconnect",
        "dns-prefetch",
        "prefetch",
        "preload",
        "modulepreload",
        "prerender",
    ] {
        let html =
            format!(r#"<head><link rel="{rel}" href="https://t.example/x"></head><p>Hi</p>"#);
        assert_eq!(ready(&html), "<head></head><p>Hi</p>", "{rel}");
    }
}

#[test]
fn a_link_that_isnt_only_a_stylesheet_is_removed() {
    for link in [
        r#"<link rel="stylesheet preconnect" href="https://t.example/">"#,
        r#"<link rel="alternate stylesheet" href="https://t.example/">"#,
        r#"<LINK REL=PreConnect HREF=https://t.example/>"#,
        r#"<link rel="icon" href="https://t.example/i.ico">"#,
        r#"<link href="https://t.example/no-rel">"#,
        r#"<link rel="" href="https://t.example/">"#,
        // Entities aren't decoded: these don't match, so they go.
        r#"<link rel="pre&#99;onnect" href="https://t.example/">"#,
        r#"<link rel="style&#115;heet" href="https://t.example/">"#,
        r#"<link rel="stylesheet&Tab;preconnect" href="https://t.example/">"#,
    ] {
        assert_eq!(ready(&format!("{link}<p>Hi</p>")), "<p>Hi</p>", "{link}");
    }
}

#[test]
fn a_stylesheet_stays() {
    for link in [
        r#"<link rel="stylesheet" href="https://shop.example/mail.css">"#,
        r#"<link rel=STYLESHEET href=https://shop.example/mail.css>"#,
        "<link rel=\" stylesheet\t\" href=\"https://shop.example/mail.css\">",
    ] {
        let html = format!("<head>{link}</head><p>Hi</p>");
        assert_eq!(ready(&html), html, "{link}");
    }
}

#[test]
fn a_link_anywhere_in_the_document_is_removed() {
    let html = concat!(
        "<p>a<link rel=preconnect href=https://t.example/1>b</p>",
        "<table><tr><td><link rel=prefetch href=https://t.example/2></td></tr></table>",
        "<svg><link rel=preconnect href=https://t.example/3><rect/></svg><p>after</p>",
    );
    // In SVG a `<link>` isn't void, and lol_html takes the `</svg>` that
    // closes it implicitly as its end tag: unwrapped, the svg loses its own.
    // Harmless: `<p>` closes an open svg anyway, and real SVG has no `<link>`.
    assert_eq!(
        ready(html),
        "<p>ab</p><table><tr><td></td></tr></table><svg><rect/><p>after</p>"
    );
}

#[test]
fn noscript_is_unwrapped_and_a_link_inside_it_removed() {
    let html = "<head><noscript><link rel=preconnect href=https://t.example/></noscript></head>\
                <noscript><p>No scripts</p></noscript>";
    assert_eq!(ready(html), "<head></head><p>No scripts</p>");
}

#[test]
fn nested_noscript_settles() {
    let html = "<noscript><noscript><noscript><link rel=dns-prefetch href=//t.example></noscript></noscript></noscript>";
    assert_eq!(ready(html), "");
}

#[test]
fn a_link_hidden_from_a_scripting_parse_is_still_removed() {
    // A browser running scripts reads `<p alt="` as noscript's raw text and
    // the link as markup; one with scripts off reads the link as alt text.
    // Either way, what's handed over has no link a parser would see.
    let html = r#"<noscript><p alt="</noscript><link rel=preconnect href=https://t.example/>">x"#;
    let out = ready(html);
    assert!(!out.to_ascii_lowercase().contains("noscript"), "{out}");
    assert_eq!(prepare_original(&out).as_deref(), Ok(out.as_str()));
    assert!(links(&out).is_empty(), "{out}");
}

#[test]
fn noscript_nested_past_the_limit_is_refused() {
    // A noscript's content is raw text to lol_html, so each level of
    // nesting takes a pass of its own.
    let nested = |levels: usize| {
        "<noscript>".repeat(levels)
            + "<link rel=preconnect href=https://t.example/>"
            + &"</noscript>".repeat(levels)
    };
    // One pass per level, one to remove the link they hid, one to confirm.
    assert_eq!(prepare_original(&nested(MAX_PASSES - 2)).as_deref(), Ok(""));
    assert_eq!(
        prepare_original(&nested(MAX_PASSES - 1)),
        Err(OriginalError::DidNotSettle)
    );
    assert_eq!(
        prepare_original(&nested(20)),
        Err(OriginalError::DidNotSettle)
    );
}

#[test]
fn the_hostile_corpus_is_left_with_stylesheets_only() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hostile");
    for entry in std::fs::read_dir(dir).expect("corpus") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("html") {
            continue;
        }
        let html = std::fs::read_to_string(&path).expect("read");
        let out = ready(&html);
        assert_eq!(
            prepare_original(&out).as_deref(),
            Ok(out.as_str()),
            "{path:?} settles"
        );
        for rel in links(&out) {
            assert!(
                is_stylesheet(rel.as_deref()),
                "{path:?}: a link with rel {rel:?} stayed"
            );
        }
    }
}

/// Every `<link>`'s `rel`, as lol_html parses the document.
fn links(html: &str) -> Vec<Option<String>> {
    let found = std::cell::RefCell::new(Vec::new());
    let settings =
        RewriteStrSettings::new().append_element_content_handler(element!("link", |el| {
            found.borrow_mut().push(el.get_attribute("rel"));
            Ok(())
        }));
    rewrite_str(html, settings).expect("parse");
    found.into_inner()
}
