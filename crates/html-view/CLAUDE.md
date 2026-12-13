# Claude Context: neverlight-mail-html-view

The protocol between a client and the HTML view helper (#35, #36), and the
client side: `locate` / `search_path` (beside the binary, then the OS's
install place, macOS: `NeverlightMail.app/Contents/Helpers`, then `PATH`;
`cfg(target_os)` picks), `Helper` (a child process, stderr to the log, killed
on drop), `Connection` (the hello and the messages, over any stream: tests
use `tokio::io::duplex`); `split` gives a sending half (`Requests`,
`HelperRequests`, which owns the process) and a reading half (`Events`), so
one task sends while another reads. `PROTOCOL.md` is the contract the helpers
implement; `protocol_tests.rs` pins its exact JSON, so a change to the wire
format fails there first.

- Used by the frontends only (TUI, COSMIC); core, oauth, html-safe-md and
  test-support ban it in their `deny.toml`.
- No engine crates, ever: WPE and WebKitGTK are LGPL and run in the helper,
  a separate program (`deny.toml` bans webkit2gtk, webkit6, wry, objc2-web-kit…).
- A new message or field: change `protocol.rs`, `PROTOCOL.md` and the golden
  test together, and bump `PROTOCOL` if an existing helper would misread it.
