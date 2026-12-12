use super::*;

#[test]
fn shallow_html_is_unchanged() {
    let html = r#"<p>Hi <b>there</b>,<br>see <a href="https://click.example/?a>b" title="x > y">this</a>.</p><hr>"#;
    assert_eq!(limit_depth(html, 3), html);
}

#[test]
fn elements_past_the_limit_lose_their_tags_but_keep_their_text() {
    let html = "<blockquote><blockquote><blockquote>deep</blockquote></blockquote></blockquote><p>after</p>";
    assert_eq!(
        limit_depth(html, 2),
        "<blockquote><blockquote>deep</blockquote></blockquote><p>after</p>"
    );
}

#[test]
fn void_elements_dont_nest() {
    let html = "<p>a<br>b<br>c<hr></p>";
    assert_eq!(limit_depth(html, 1), html);
}

#[test]
fn void_elements_past_the_limit_are_dropped() {
    assert_eq!(limit_depth("<b><i>x<br>y</i></b>", 1), "<b>xy</b>");
}

#[test]
fn closing_tags_match_their_own_opening() {
    // The kept <p> closes after the dropped elements inside it.
    let html = "<p><b><i><u>x</u></i></b>tail</p><p>next</p>";
    assert_eq!(limit_depth(html, 2), "<p><b>x</b>tail</p><p>next</p>");
}

#[test]
fn escaped_text_is_not_a_tag() {
    let html = "<p>&lt;b&gt;not a tag&lt;/b&gt;</p>";
    assert_eq!(limit_depth(html, 1), html);
}

#[test]
fn an_unclosed_tag_at_the_end_is_kept_as_is() {
    assert_eq!(limit_depth("<p>x</p><a href=\"y", 5), "<p>x</p><a href=\"y");
}
