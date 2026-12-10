# Neverlight Mail

A personal, privacy-first JMAP mail client for Linux and macOS/iOS. Where
privacy and strict RFC conformance conflict, privacy wins.

JMAP only: no IMAP, no SMTP. Sending goes through `EmailSubmission/set`, push
through EventSource.

## Clients

| App | Platform | Docs |
|-----|----------|------|
| [COSMIC desktop](apps/cosmic) | Linux (COSMIC) | [README](apps/cosmic/README.md) |
| [Terminal](apps/tui) | Linux, macOS | [README](apps/tui/README.md) |
| [Native Apple](apps/macos) | macOS, iOS | [README](apps/macos/README.md) |

All three share one engine and the same config and credential handling.

## Crates

| Crate | Purpose |
|-------|---------|
| [neverlight-mail-core](crates/core) | Headless JMAP engine: sync, SQLite cache, send, push, config |
| [neverlight-mail-oauth](crates/oauth) | OAuth 2.0 for native public clients (discovery, dynamic registration, PKCE) |
| [neverlight-mail-html-safe-md](crates/html-safe-md) | Untrusted HTML to safe markdown: no remote fetches, no scripts, no tracking pixels |

None of them are published to crates.io.

## Building

Requires [rustup](https://rustup.rs) and [mise](https://mise.jdx.dev). The
Rust toolchain is pinned in `rust-toolchain.toml`; `just`, and on macOS
`xcodegen`, `ripgrep` and `jq`, are pinned in `mise.toml` / `mise.lock`. The
macOS app also needs Xcode.

```sh
mise install          # pinned dev tools (rustup picks up the toolchain on first cargo run)
just check            # fmt, clippy (warnings are errors), tests
just cosmic run       # COSMIC client (Linux; see apps/cosmic for system packages)
just tui run          # terminal client
just mac build        # Rust FFI + Swift bindings + Xcode project
```

The core's integration suites run against Stalwart and Cyrus in CI; see
[server interoperability](crates/core/docs/interop.md) for what passes where
and how the servers differ.

## License

MIT OR Apache-2.0, per crate (see each crate's `LICENSE*` files).
