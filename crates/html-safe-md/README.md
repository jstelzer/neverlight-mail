# html-safe-md

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](LICENSE-MIT)

Convert untrusted HTML into safe, readable markdown. No remote fetches, no scripts, no tracking pixels.

Built for email. Useful anywhere you need to render HTML from an untrusted source without a webview or JavaScript execution.

## Quick Start

```rust
// Sanitize HTML to markdown with default email-tuned config
let md = neverlight_mail_html_safe_md::sanitize_html("<p>Hello <strong>world</strong></p>");
assert!(md.contains("**world**"));

// Render an email body (prefers plain text, falls back to sanitized HTML)
let md = neverlight_mail_html_safe_md::render_email(
    Some("Hey, just following up on our conversation from yesterday.\n\nLet me know."),
    Some("<p>HTML version</p>"),
);
assert!(md.contains("following up"));
```

## The Problem

HTML in email (and app stores, RSS feeds, CMS content) is a privacy and security minefield:

- **Tracking pixels** — `<img>` tags that phone home when you open a message
- **Remote image loads** — leak your IP, client, and read-time to senders
- **JavaScript** — rare in email, devastating when it lands
- **CSS exfiltration** — fingerprinting and data leaks via style rules
- **Layout tables** — produce garbage when naively converted to markdown

The standard approaches are both bad:

1. **Full webview rendering** — you're running the sender's code
2. **Plain text only** — loses all structure, links, formatting

## The Solution

A middle path: **sanitize HTML down to semantic content, then convert to markdown.**

```text
untrusted HTML
  → size and nesting caps (so parsing stays fast)
  → ammonia (allowlist-based sanitizer, strips everything dangerous)
  → htmd (structural conversion to markdown; text that looks like markdown is escaped)
  → safe markdown string
```

The output is a plain string. What you render it with — iced, ratatui, egui, a terminal pager — is your business.

## What Survives

Only semantic tags that produce meaningful markdown:

- **Block:** `p`, `br`, `hr`, `blockquote`, `pre` (always a fenced code block, so its text can't turn into markdown)
- **Headings:** `h1`–`h6`
- **Inline:** `b`, `strong`, `i`, `em`, `code`, `s`, `del`, `u`, `small`, `sub`, `sup`
- **Lists:** `ul`, `ol`, `li`
- **Links:** `a`, to the web and mail only (`http:`, `https:`, `mailto:`;
  `is_followable`, #281). Any other link, from HTML or plain text, is shown
  as its text: an `smb:` link mounts the sender's share, `file:` opens a
  local file, an app's scheme starts that app. The frontends check again
  when a link is clicked.

## What Gets Killed

Everything else. Text content inside stripped tags is preserved — only the tags are removed.

- `<img>` — no remote fetches, no tracking pixels, no beacon GIFs
- `<table>`, `<tr>`, `<td>` — layout tables that produce markdown soup
- `<style>` — CSS exfiltration and fingerprinting
- `<script>` — obvious
- `<iframe>`, `<object>`, `<embed>` — embedded content
- `<form>`, `<input>` — phishing vectors
- MSO conditionals — Office junk
- All inline `style=""` attributes

## API

```rust
// Core: sanitize any untrusted HTML to markdown
neverlight_mail_html_safe_md::sanitize_html(html: &str) -> String

// With custom config (extra tags, size limits)
neverlight_mail_html_safe_md::sanitize_html_with(html: &str, config: &Config) -> String

// Email convenience: prefers plain text, falls back to sanitized HTML
neverlight_mail_html_safe_md::render_email(text_plain: Option<&str>, text_html: Option<&str>) -> String

// Email plain text output (no markdown, uses html2text for fallback)
neverlight_mail_html_safe_md::render_email_plain(text_plain: Option<&str>, text_html: Option<&str>) -> String

// Whether a link from a message may be followed: the web and mail (#281)
neverlight_mail_html_safe_md::is_followable(url: &str) -> bool

// Detect junk/stub plain text parts
neverlight_mail_html_safe_md::is_junk_plain(text: &str) -> bool

// The original HTML, for a renderer that shows it (#35): see below
neverlight_mail_html_safe_md::prepare_original(html: &str) -> Result<String, OriginalError>
```

### Configuration

```rust
use neverlight_mail_html_safe_md::Config;

let config = Config {
    max_html_bytes: 256 * 1024,  // default: 512 KB
    max_md_chars: 100_000,       // default: 200K
    extra_tags: Default::default(),
};
let md = neverlight_mail_html_safe_md::sanitize_html_with(html, &config);
```

## Safety Limits

- **Input truncation:** HTML larger than 512 KB is truncated before processing,
  at the last whole character, in both the markdown and the plain-text path
- **Output cap:** Markdown output capped at 200K characters
- **Nesting:** elements nested more than 100 deep lose their tags and keep
  their text. The converters walk the document recursively; a message nesting
  a few thousand `<blockquote>` or `<b>` overflowed a render thread's stack,
  and a stack overflow aborts the process
- **Nesting, before parsing:** the HTML parser is quadratic in nesting depth
  (100,000 nested `<div>`, 500 KB, took about 10 s per render). A scanner
  ahead of it drops start tags nested more than 256 deep, with their end
  tags, keeping their text. It counts only elements the parser keeps open
  (not `<p>`, `<li>`, `<td>` and other elements whose end is implied, nor
  markup in comments, scripts or attributes), so mail under the cap is passed
  on unchanged
- **Plain-text width:** past about 40 levels of quotes or lists the text
  overflows 80 columns rather than coming out empty

## Hostile Mail

`tests/hostile.rs` renders a corpus of hostile mail
([`tests/fixtures/hostile/`](tests/fixtures/hostile)): remote images in every
attribute, CSS, frames, resource hints, SVG and MathML, markup that mutates
when reparsed, encoded URLs, unsafe link schemes, and text that turns into
markdown syntax. Each URL a client would fetch is on `leak.invalid`. The
output is parsed with pulldown-cmark (what the COSMIC client renders with) and
must hold no image, no fetched URL outside plain text, and no link but the
web and mail (`is_followable`). `tests/limits.rs` runs deep nesting,
oversized input and multibyte text at the limits on a 2 MiB render-thread
stack, with peak memory measured, and nesting near the input cap within a
time bound.

A message that gets past it belongs in the corpus: add a fixture.

## The Original HTML

"Show original" (#35) renders the message's own HTML in a locked-down
webview: WKWebView on macOS/iOS, WPE WebKit on Linux. It blocks every load
with three layers (content filter, CSP, dead proxy). Each layer has a gap
of its own (#119): a CSP doesn't cover resource hints, so
`<link rel=preconnect>` connects to the sender with the CSP alone, and a
DNS lookup is an open receipt. `prepare_original` closes that before any
renderer sees the HTML:

- **Every `<link>` but a stylesheet is removed.** An allowlist: a `rel`
  written with entities, or a hint added to HTML later, is removed too. The
  stylesheet's own load is still up to the renderer's layers.
- **`<noscript>` is unwrapped.** The renderers run without JavaScript and show
  its content; lol_html parses it as raw text, as a browser running scripts
  would. The rewrite repeats until a pass changes nothing, so nothing hides
  inside one. A message nested past the limit is `OriginalError::DidNotSettle`,
  and the frontend shows it safe.
- **Everything else is passed through byte for byte.**

## Email Junk Detection

Many emails include both `text/plain` and `text/html`. The plain version is preferred (already safe), but some senders use it as a stub:

```
View this email in your browser
```

Others send the HTML version's source as the plain part: hundreds of lines of its stylesheet, then the text (#285).

`render_email` and `render_email_plain` detect both (empty, under 40 chars, ≤2 lines, or more than half the non-blank lines CSS or HTML tags) and fall through to the HTML sanitization pipeline. With no HTML, the plain part is shown as it is.

## Design Principles

- **Allowlist, not denylist.** New HTML features are blocked by default.
- **Text content is sacred.** Stripped tags lose their markup, not their content.
- **No remote fetches.** Zero network activity. If it's not inline, it doesn't exist.
- **No framework coupling.** Output is a string. Rendering is your problem.
- **Sane defaults, configurable when needed.** Tuned for email. Override for other contexts.

## Use Cases

- **Email clients** — [neverlight-mail](https://github.com/jstelzer/neverlight-mail) (the origin of this crate)
- **App stores** — safely render app descriptions from upstream sources
- **RSS/feed readers** — untrusted HTML from feeds, same threat model
- **CMS/comment systems** — anywhere user-submitted HTML needs safe display

## Dependencies

- [`ammonia`](https://crates.io/crates/ammonia) — HTML sanitization
- [`htmd`](https://crates.io/crates/htmd) — HTML to markdown conversion (Apache-2.0)
- [`html2text`](https://crates.io/crates/html2text) — HTML to plain text fallback
- [`lol_html`](https://crates.io/crates/lol_html) — streaming rewriter for the original HTML (BSD-3-Clause)

No UI framework dependencies. Stable Rust. No unsafe.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

---

*"Display the message. Not the sender's agenda."*
