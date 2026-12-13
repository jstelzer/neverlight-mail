# neverlight-mail-html-view

A message's original HTML ("Show original", #35), shown by a helper program
that runs the platform's own web engine: WPE WebKit on Linux, `WKWebView` on
macOS (#36). The clients never link an engine: this crate finds the helper,
starts it and talks to it over its stdin and stdout.

```rust,no_run
use neverlight_mail_html_view::protocol::{FromHelper, Mode, ModeName, RemoteContent, Show, ToHelper};
use neverlight_mail_html_view::{Helper, locate};

# async fn run(html: String) -> Result<(), Box<dyn std::error::Error>> {
let Some(program) = locate() else { return Ok(()) }; // no helper: Safe only
let mut helper = Helper::start(&program).await?;
if helper.offers(ModeName::Snapshot) {
    helper.send(&ToHelper::Show(Show {
        html,
        parts: vec![],
        remote: RemoteContent::Blocked,
        mode: Mode::Snapshot { width: 800, scale: 2.0 },
    })).await?;
    if let Some(FromHelper::Snapshot { png, .. }) = helper.recv().await? {
        // draw it
        let _ = png;
    }
}
helper.close().await?;
# Ok(())
# }
```

- **The protocol:** `PROTOCOL.md`. JSON lines; the helper says hello first,
  with its protocol version and the modes it can show here (a window, or PNG
  snapshots for a terminal that draws images).
- **Finding the helper:** `locate()` looks beside the running program, then
  where the OS installs it (macOS: inside `NeverlightMail.app`), then `PATH`.
  The helpers: `apps/macos` (Swift, `WKWebView`) and `apps/html-view-wpe`
  (Linux: Python, WPE WebKit through PyGObject; its launcher goes on `PATH`).
  No helper means the message stays Safe only (html-safe-md).
- **What it doesn't do:** no network requests, and no engine, UI or other
  workspace crate in its dependency tree (`deny.toml`). The helper gets HTML
  core already fetched and prepared, never a credential.

Licensed MIT OR Apache-2.0. The helpers load their engines (WPE is LGPL) as
separate programs.
