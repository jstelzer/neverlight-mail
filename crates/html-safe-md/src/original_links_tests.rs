use super::*;

fn urls(links: &[OriginalLink]) -> Vec<&str> {
    links.iter().map(|l| l.url.as_str()).collect()
}

fn texts(links: &[OriginalLink]) -> Vec<&str> {
    links.iter().map(|l| l.text.as_str()).collect()
}

#[test]
fn links_are_listed_in_order_each_once() {
    let html = r#"<p><a href="https://a.example/">A</a> <a href="mailto:b@example.com">B</a>
        <map><area href="https://c.example/" alt="C"></map> <a href="https://a.example/">A again</a></p>"#;
    let links = original_links(html);
    assert_eq!(
        urls(&links),
        [
            "https://a.example/",
            "mailto:b@example.com",
            "https://c.example/"
        ]
    );
    assert_eq!(texts(&links), ["A", "B", "C"]);
}

#[test]
fn only_web_and_mail_links() {
    let html = r#"<a href="javascript:alert(1)">j</a><a href="data:text/html,x">d</a>
        <a href="file:///etc/passwd">f</a><a href="cid:x">c</a><a href="/relative">r</a><a>none</a>
        <a href=" HTTP://Shop.Example/ ">ok</a>"#;
    let links = original_links(html);
    assert_eq!(urls(&links), ["HTTP://Shop.Example/"]);
    assert_eq!(texts(&links), ["ok"]);
}

#[test]
fn entities_in_hrefs_are_decoded() {
    let html = r#"<a href="https://t.example/c?u=1&amp;v=2&#38;w=3&#x26;x=4&nope;y&amp">x</a>"#;
    assert_eq!(
        urls(&original_links(html)),
        ["https://t.example/c?u=1&v=2&w=3&x=4&nope;y&amp"]
    );
}

#[test]
fn the_text_is_what_the_link_says() {
    let html = r#"<a href="https://t.example/1">
            Read   the <b>full</b>&nbsp;story &amp; more&rarr;
        </a>
        <a href="https://t.example/2"><img src="cid:logo" alt="Shop logo"></a>
        <a href="https://t.example/3"><img src="cid:x"></a>
        <a href="https://t.example/4">Click<b>here</b></a>"#;
    let links = original_links(html);
    assert_eq!(
        texts(&links),
        ["Read the full story & more→", "Shop logo", "", "Clickhere"]
    );
}

#[test]
fn a_repeated_address_keeps_its_first_text_or_gets_one() {
    let html = r#"<a href="https://t.example/"><img src="cid:x"></a>
        <a href="https://t.example/">Shop now</a>
        <a href="https://t.example/">Shop again</a>"#;
    let links = original_links(html);
    assert_eq!(texts(&links), ["Shop now"]);
}

#[test]
fn long_text_is_cut() {
    let words = "word ".repeat(40);
    let html = format!(r#"<a href="https://t.example/">{words}</a>"#);
    let text = &original_links(&html)[0].text;
    assert!(text.ends_with('…'));
    assert_eq!(text.chars().count(), TEXT_CHARS + 1);
}

#[test]
fn decoding_leaves_unknown_and_unterminated_references() {
    assert_eq!(decode_entities("a &amp b"), "a &amp b");
    assert_eq!(
        decode_entities("&verylongentityname;"),
        "&verylongentityname;"
    );
    assert_eq!(decode_entities("&#xZZ;&#99999999;"), "&#xZZ;&#99999999;");
    assert_eq!(decode_entities("&lt;&gt;&quot;&apos;"), "<>\"'");
}
