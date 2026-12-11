# Architecture

One Cargo workspace: three libraries, three frontends, and a test helper.
Each crate's `CLAUDE.md` covers its internals; this page covers how they fit
together and the rules that keep them that way.

## Crate graph

```
html-safe-md ─┐
              ├──> core ──> cosmic (COSMIC desktop)
oauth ────────┤        ├──> tui (terminal)
              │        └──> ffi ──> SwiftUI app (macOS, iOS)
              └───────────> (each frontend also uses oauth directly)

test-support ──> core's integration tests only (a dev-dependency)
```

| Crate | Path | Role |
|---|---|---|
| `neverlight-mail-html-safe-md` | `crates/html-safe-md` | untrusted HTML to safe markdown; no network |
| `neverlight-mail-oauth` | `crates/oauth` | OAuth for native public clients; owns the one HTTP client builder |
| `neverlight-mail-core` | `crates/core` | headless JMAP engine: sync, SQLite cache, send, push, config, credentials |
| `neverlight-mail-test-support` | `crates/test-support` | env-driven helpers for core's integration suites |
| `neverlight-mail` | `apps/cosmic` | COSMIC desktop client |
| `neverlight-mail-tui` | `apps/tui` | ratatui terminal client |
| `neverlight-mail-ffi` | `apps/macos/neverlight-mail-ffi` | swift-bridge layer the SwiftUI app links as a static library |

Everything a client does with mail goes through core; the frontends hold UI
state only. Shared code goes into core, never from one frontend to another.

## Invariants

`just check-architecture` (part of `just check`, so every CI run) enforces
these. A failure names the rule and where it was broken.

**Dependencies, per crate.** Each workspace member has a `deny.toml` listing
crates its own dependency tree must not contain, each with its reason;
cargo-deny checks every member separately, so a ban on one crate doesn't
restrict another. A member without a `deny.toml` fails the check.

| Crate | Must not depend on |
|---|---|
| core, oauth, html-safe-md, test-support | any GUI or terminal UI crate (libcosmic, iced, winit, wgpu, ratatui, crossterm) |
| core, test-support | any frontend |
| oauth, html-safe-md | any other workspace crate |
| oauth | `keyring`, `dirs`: config and credential storage belong to its callers |
| html-safe-md | any HTTP client or socket crate (reqwest, hyper, h2, ureq, curl, …) |
| each frontend | the other frontends |

**Code rules.**

- **One HTTP client builder.** Every HTTP client starts from
  `neverlight_mail_oauth::http_client_builder()`, so TLS trust (the bundled
  webpki roots; a test CA only in test builds) is decided in one place.
  Constructing a `reqwest` client anywhere else fails the check.
- **No sockets in html-safe-md.** No `std::net`, `TcpStream`, `UdpSocket` or
  `TcpListener`: rendering a message can't reach the network.
- **No lint suppression.** `#[allow(...)]` and `#[expect(...)]` fail the
  check unless listed in the recipe's exceptions, each with its reason. There
  are two: `clippy::type_complexity` in core's `store/commands.rs`, and
  `clippy::unnecessary_cast` on swift-bridge's generated FFI glue.

## Across the FFI

The Swift app sees only what `neverlight-mail-ffi/src/bridge/declarations.rs`
declares. The Swift and C bindings generated from it are committed
(`neverlight-mail-ffi/generated/`), so an FFI change shows in its PR as Swift
too, and `just all` on macOS fails if they're out of date.
