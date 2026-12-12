use super::*;

const MAX: usize = 50;

fn capped(html: &str) -> String {
    limit_raw_depth(html, MAX)
}

/// How many times `needle` occurs in `s`.
fn count(s: &str, needle: &str) -> usize {
    s.matches(needle).count()
}

#[test]
fn mail_under_the_cap_is_unchanged() {
    let html = r#"<!DOCTYPE html><html><head><style>p > a { color: red }</style></head>
<body><table><tr><td><div class="x"><p>Hi <b>there</b>, <a href="https://e.example/?a=1&b=2">link</a><br>
<img src="cid:x" alt="a > b"><ul><li>one<li>two</ul></div></td></tr></table>
<!-- <div><div> --><script>if (a < b) { document.write("<div>") }</script></body></html>"#;
    assert_eq!(capped(html), html);
}

#[test]
fn nesting_past_the_cap_loses_its_tags_and_keeps_its_text() {
    let html = format!(
        "{}deepest{}<p>after</p>",
        "<div>".repeat(500),
        "</div>".repeat(500)
    );
    let out = capped(&html);
    assert_eq!(count(&out, "<div>"), MAX);
    assert_eq!(count(&out, "</div>"), MAX);
    assert!(
        out.contains("deepest") && out.ends_with("<p>after</p>"),
        "{out}"
    );
}

#[test]
fn elements_that_dont_nest_arent_counted() {
    for tag in [
        "<p>",
        "<li>",
        "<td>",
        "<tr>",
        "<option>",
        "<dd>",
        "<br>",
        "<img src=x>",
    ] {
        let html = tag.repeat(500);
        assert_eq!(capped(&html), html, "{tag}");
    }
    // A second <a> straight inside one closes it.
    let html = "<a href=x>x".repeat(500);
    assert_eq!(capped(&html), html);
    // With a block between, the parser keeps both open: they count.
    let html = "<a href=x><div>".repeat(500);
    assert_eq!(count(&capped(&html), "<a "), MAX / 2);
}

#[test]
fn an_end_tag_closes_what_is_open_inside_it() {
    // Unclosed <span>s close with their <div>: no depth builds up.
    let html = "<div><span><font>x</div>".repeat(500);
    assert_eq!(capped(&html), html);
}

#[test]
fn stray_end_tags_dont_hide_nesting() {
    // The parser ignores </span> with no <span> open; so does the count.
    let html = "<div></span>".repeat(500);
    assert_eq!(count(&capped(&html), "<div>"), MAX);
}

#[test]
fn markup_in_text_comments_and_attributes_isnt_counted() {
    let inner = "<div>".repeat(500);
    for html in [
        format!("<script>{inner}</script>"),
        format!("<STYLE>{inner}</style >"),
        format!("<textarea>{inner}</textarea>"),
        format!("<!--{inner}-->"),
        format!("<a title=\"{inner}\">x</a>"),
        format!("<a title='{inner}'>x</a>"),
    ] {
        assert_eq!(capped(&html), html);
    }
}

#[test]
fn a_quote_inside_an_unquoted_value_is_literal() {
    // As in the tokenizer: `it's` doesn't open a quote that would hide the
    // tags after it.
    let html = "<div title=it's>".repeat(500);
    assert_eq!(count(&capped(&html), "<div "), MAX);
}

#[test]
fn self_closing_counts_except_in_svg() {
    // `/>` doesn't close an HTML element.
    assert_eq!(count(&capped(&"<div/>".repeat(500)), "<div/>"), MAX);
    let svg = format!("<svg>{}</svg>", "<path d=\"M0 0\"/>".repeat(500));
    assert_eq!(capped(&svg), svg);
}

#[test]
fn counting_resumes_after_a_capped_run() {
    let deep = format!("{}x{}", "<div>".repeat(200), "</div>".repeat(200));
    let out = capped(&format!("{deep}{deep}"));
    assert_eq!(count(&out, "<div>"), 2 * MAX);
    assert_eq!(count(&out, "</div>"), 2 * MAX);
}

#[test]
fn a_lone_angle_bracket_is_text() {
    let html = "a < b and c <3 and <> and </ >";
    assert_eq!(capped(html), html);
}
