# neverlight-mail-macos

macOS (and eventually iOS) SwiftUI frontend for [neverlight-mail-core](../neverlight-mail-core). Native Apple UI powered by the shared Rust mail engine.

## Architecture

```
neverlight-mail-core    (Rust crate — IMAP, SMTP, MIME, cache, keyring)
        │
   swift-bridge         (direct Rust↔Swift codegen, no C middleman)
        │
neverlight-mail-macos   (SwiftUI app — this repo)
```

**Rust owns:** IMAP/SMTP, MIME parsing, HTML sanitization, SQLite cache, sync logic, encryption, credential storage.

**Swift owns:** SwiftUI rendering, macOS system integration (Notification Center, Keychain), platform look-and-feel.

Swift is a consumer of the engine. No mail logic lives here.

## FFI Bridge

The core crate needs a sibling interop layer to expose a Swift-friendly surface:

- **Crate:** `neverlight-mail-ffi` (or `neverlight-mail-swift`)
- **Exports:** C ABI or swift-bridge types — strings, ints, byte buffers, arrays
- **Hides:** melib internals and Rust-specific types
- **Goal:** keep `neverlight-mail-core` clean; let the bridge evolve independently

### Bridge: [swift-bridge](https://github.com/chinedufn/swift-bridge)

Direct Rust↔Swift codegen with no C middleman. Since this project only targets Apple platforms, there's no reason to pay for multi-language abstraction (UniFFI) or manual header management (raw C ABI). One boundary, one language pair.

Async works in both directions — Rust `async fn` becomes Swift `async`, and `Result<T, E>` maps to Swift typed `throws(E)` (Swift 5.9+). This covers the core's API shape cleanly:

```rust
#[swift_bridge::bridge]
mod ffi {
    extern "Rust" {
        type MailError;
        type FolderList;

        async fn fetch_folders(account: &str) -> Result<FolderList, MailError>;
        async fn send_message(draft: &str) -> Result<(), MailError>;
    }
}
```

```swift
do {
    let folders = try await fetch_folders("personal")
} catch let error as MailError {
    // native Swift error handling
}
```

Latest release: 0.1.59  — actively maintained, quarterly releases.

## What the App Does

- Display folders and message summaries from the core's `models`
- Trigger actions (move, flag, delete, send) that route to Rust
- Render message bodies (Rust returns text/markdown via `mime` module)
- Manage accounts via `config` module
- Search via FTS5 (already in the core's `store`)

## Multi-Platform Picture

```
neverlight-mail-core        shared engine (this exists)
├── neverlight-mail         COSMIC desktop client (Linux, exists)
├── neverlight-mail-tui     ratatui terminal client (planned)
├── neverlight-mail-macos   SwiftUI macOS app (this repo)
└── neverlight-mail-ios     SwiftUI iOS app (future, shares this codebase)
```

iOS reuse is straightforward once the bridge exists — same SwiftUI, same engine, add APNS.

## Dev Workflow

Primary development stays on Linux. This repo is a separate checkout specifically so macOS/iOS work doesn't create branch drift or sync headaches with the main codebase.

macOS-specific work (Xcode, SwiftUI, bridge testing) happens on the M4 Max.

## Open Questions

- [x] **Bridge tech:** swift-bridge — direct Rust↔Swift, no C middleman
- [x] **Async bridging:** swift-bridge maps `async fn` + `Result<T,E>` to Swift `async throws(E)` natively
- [ ] **PoC:** Minimal bridge crate calling one async core function from SwiftUI, round-trip a DTO
- [ ] **Xcode project structure:** Workspace with SPM package for the Rust staticlib?
- [ ] **CI:** Cross-compile story for the Rust side on macOS runners?

## License

GPL-3.0-or-later
