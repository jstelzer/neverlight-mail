use super::*;

#[test]
fn links_are_listed_in_order_each_once() {
    let html = r#"<p><a href="https://a.example/">A</a> <a href="mailto:b@example.com">B</a>
        <map><area href="https://c.example/" alt="C"></map> <a href="https://a.example/">A again</a></p>"#;
    assert_eq!(
        original_links(html),
        [
            "https://a.example/",
            "mailto:b@example.com",
            "https://c.example/"
        ]
    );
}

#[test]
fn only_web_and_mail_links() {
    let html = r#"<a href="javascript:alert(1)">j</a><a href="data:text/html,x">d</a>
        <a href="file:///etc/passwd">f</a><a href="cid:x">c</a><a href="/relative">r</a><a>none</a>
        <a href=" HTTP://Shop.Example/ ">ok</a>"#;
    assert_eq!(original_links(html), ["HTTP://Shop.Example/"]);
}

#[test]
fn entities_in_hrefs_are_decoded() {
    let html = r#"<a href="https://t.example/c?u=1&amp;v=2&#38;w=3&#x26;x=4&nope;y&amp">x</a>"#;
    assert_eq!(
        original_links(html),
        ["https://t.example/c?u=1&v=2&w=3&x=4&nope;y&amp"]
    );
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
