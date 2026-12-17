use super::is_junk_plain;
use crate::{render_email, render_email_plain};

#[test]
fn empty_is_junk() {
    assert!(is_junk_plain(""));
}

#[test]
fn whitespace_only_is_junk() {
    assert!(is_junk_plain("   \n\t  \n  "));
}

#[test]
fn short_stub_is_junk() {
    assert!(is_junk_plain("Click here to view"));
}

#[test]
fn real_content_not_junk() {
    let real = "Hey,\n\nJust wanted to follow up on our conversation from yesterday.\n\nLet me know what you think.\n\nThanks";
    assert!(!is_junk_plain(real));
}

// ── a plain part that is its HTML's source (#285) ─────────

/// A plain part that is its HTML's source (#285), shaped like a sender's
/// order mail: the stylesheet, a tag's leftovers, then the text at the end.
const STYLESHEET_PLAIN: &str = "@font-face {
\t\t\t\tfont-family: 'Display Bold';
\t\t\t\tsrc:url('https://images.example.com/fonts/Display-Bold.ttf') format('truetype'),
                    url('https://cdn.example.com/fonts/Display-Bold.otf') format('opentype');
\t\t\t}
            @font-face { font-family: 'UI Text'; src: local('UI Text'), url('https://images.example.com/fonts/UI-Text.woff'); }
            body, ol, p, ul {
                margin: 0
            }
            body {
                background-color: white;
                font-family: 'Text Regular', -apple-system, Helvetica, Arial, sans-serif !important;
                padding: 0;
            }
            a, a:link, a:visited {
                color: rgb(0, 102, 204);
            }
            .main-header {
                margin: 0 16%;
                text-align: center;
            }
            .merch-tile img {
                height: 192px;
                width: 324px;
            }
                <h1 style=\"font-family: Display Semibold, Helvetica, Arial, sans-serif !important;
                font-weight: 500; margin: 30px 0 4px 0; font-size: 14px;
                letter-spacing: -0.224px; border-bottom: none;\">
                    We can help in-store, too.
                Join a free session at a store near you.
\t\t\t\t\tShop Online
\t|
\t\t\t\t\t\tFind a Store";

const STYLESHEET_HTML: &str = "<html><head><style>body { margin: 0 }</style></head><body>\
    <h2>Set up your new computer with help from a Specialist.</h2>\
    <p>Talk one-on-one with a Specialist who will walk you through setup.</p>\
    <p><a href=\"https://shop.example.com/\">Shop Online</a></p></body></html>";

#[test]
fn a_plain_part_that_is_a_stylesheet_is_junk() {
    assert!(is_junk_plain(STYLESHEET_PLAIN));
}

#[test]
fn a_stylesheet_plain_part_is_skipped_for_the_html() {
    for result in [
        render_email(Some(STYLESHEET_PLAIN), Some(STYLESHEET_HTML)),
        render_email_plain(Some(STYLESHEET_PLAIN), Some(STYLESHEET_HTML)),
    ] {
        assert!(result.contains("help from a Specialist"), "{result}");
        assert!(!result.contains("font-face"), "{result}");
    }
}

#[test]
fn a_stylesheet_plain_part_with_no_html_is_still_shown() {
    let result = render_email_plain(Some(STYLESHEET_PLAIN), None);
    assert!(result.contains("We can help in-store"), "{result}");
}

#[test]
fn plain_text_with_a_snippet_autolinks_and_quotes_is_not_junk() {
    let mail = "Hi,

The header still wraps on narrow screens. This is what I have:

.main-header {
    margin: 0 16%;
}

Docs are at <https://developer.example.com/css/margin> if that helps.
Can you try it on your phone before Friday?

> On Tuesday you wrote:
> The header looks off on mobile.

Thanks,
Sam";
    assert!(!is_junk_plain(mail));
}
