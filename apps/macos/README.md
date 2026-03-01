# neverlight-mail-macos

macOS SwiftUI frontend for [neverlight-mail-core](../neverlight-mail-core). Native Apple UI powered by the shared Rust mail engine.

## Features

- **3-pane layout** — sidebar / message list / preview (NavigationSplitView)
- **Multi-account** — concurrent connect, sidebar sections per account
- **Compose & send** — new message, reply, forward with attachment support
- **Folder management** — sorted sidebar with unread badges, folder icons
- **Message browsing** — newest-first, read/star indicators, thread indentation
- **Message body** — markdown rendering with full MIME parsing
- **Inline attachments** — image previews, save-to-disk for all types
- **Full-text search** — SQLite FTS5 across subject, sender, body
- **Drag and drop** — drag messages onto folders to move
- **Context menu** — right-click for delete, move, read/star toggle, reply, forward
- **Keyboard shortcuts** — Cmd+N compose, Cmd+R refresh, delete, archive, read/star toggles
- **Transparent caching** — offline-first with cache fallback, background refresh
- **Auto-mark read** — marks messages read after 5 seconds of viewing
- **Auto-reconnect** — re-establishes stale IMAP sessions transparently

## Architecture

```
neverlight-mail-core    (Rust — IMAP, SMTP, MIME, cache, keyring)
        │
   swift-bridge         (Rust↔Swift codegen, no C middleman)
        │
neverlight-mail-ffi     (bridge crate — staticlib + generated bindings)
        │
NeverlightMail          (SwiftUI app)
```

**Rust owns:** IMAP/SMTP, MIME parsing, HTML sanitization, SQLite cache, credential storage, search.
**Swift owns:** UI rendering, macOS integration, drag-and-drop, platform look-and-feel.

## Building

Requires: Rust toolchain, [just](https://github.com/casey/just), [xcodegen](https://github.com/yonaskolb/XcodeGen), Xcode 15+.

```bash
# Full prep: build Rust FFI → copy bindings → generate Xcode project
just build

# Generate app icon from source image
just icon

# Then open in Xcode and Build & Run
open NeverlightMail/NeverlightMail.xcodeproj

# Or headless build (ad-hoc signed)
just xcode-build
```

### Just Recipes

| Recipe             | What                                                              |
|--------------------|-------------------------------------------------------------------|
| `just build`       | Rust FFI (release) → copy lib + bindings → xcodegen (default)     |
| `just build-debug` | Same but debug Rust build                                         |
| `just dev`         | Debug build → xcodegen → launch app                               |
| `just icon`        | Generate app icon asset catalog from `images/neverlight-mail.png` |
| `just xcode-build` | Headless `xcodebuild` (release)                                   |
| `just all`         | Full pipeline: build + icon + xcode-build                         |
| `just check`       | Fast `cargo check` (no linking)                                   |
| `just clean`       | Clean Rust + Xcode artifacts                                      |
| `just clean-cache` | Delete the SQLite mail cache                                      |
| `just repin`       | Re-pin imap-codec/imap-types after cargo update                   |

## FFI Bridge

The bridge exposes these operations to Swift:

| Category    | Functions                                                 |
|-------------|-----------------------------------------------------------|
| **Connect** | `ffi_resolve_accounts`, `ffi_connect_account`             |
| **Read**    | `fetch_folders`, `fetch_messages`, `fetch_body`, `search` |
| **Cache**   | `load_cached_folders`, `load_cached_messages`             |
| **Mutate**  | `move_message`, `set_flag`                                |
| **Send**    | `send_message`, `send_message_with_attachments`           |

All async, all `Result<T, String>` → Swift `async throws`.

## Multi-Platform

```
neverlight-mail-core
├── neverlight-mail         COSMIC desktop (Linux)
├── neverlight-mail-tui     ratatui terminal client
├── neverlight-mail-macos   SwiftUI macOS (this repo)
└── neverlight-mail-ios     SwiftUI iOS (future, shares this codebase)
```

## License

GPL-3.0-or-later
