# Claude Context: neverlight-mail-macos

**Last Updated:** 2026-03-08

## What This Is

macOS + iOS SwiftUI frontend for the shared Rust mail engine (`neverlight-mail-core`). Swift is a thin UI shell — all mail logic, credential storage, MIME rendering, and caching live in Rust. Both platforms share the same Swift source with `#if os()` conditionals.

**This is a JMAP-only client.** No IMAP, no SMTP, no melib. Sending uses JMAP `EmailSubmission/set`, not SMTP. Push uses JMAP EventSource SSE, not IMAP IDLE.

## Read First

- `docs/code-conventions.md` — Code style, state modeling, error handling. **You must follow this.** Shared with neverlight-mail-core: enums over boolean flags, `let-else` over nested `if let`, no `#[allow(...)]` without discussion, warnings are errors.
- `neverlight-mail-core/CLAUDE.md` — Engine architecture, JMAP design rationale.

## Repo Layout

```
neverlight-mail-macos/
├── README.md
├── TODO.md
├── CLAUDE.md                   ← this file
├── justfile                    ← build automation (macOS + iOS)
├── docs/
│   └── code-conventions.md     ← code style (shared with core)
├── images/
│   └── neverlight-mail.png     ← 1024x1024 app icon source
├── neverlight-mail-ffi/        ← Rust→Swift bridge crate
│   ├── Cargo.toml
│   ├── build.rs                ← generates Swift/C into ./generated/
│   ├── .cargo/config.toml      ← MACOSX_DEPLOYMENT_TARGET + IPHONEOS_DEPLOYMENT_TARGET
│   ├── src/
│   │   ├── lib.rs
│   │   └── bridge.rs           ← #[swift_bridge::bridge] module
│   └── generated/              ← build output (gitignored)
└── NeverlightMail/             ← Xcode project (SwiftUI app)
    ├── project.yml             ← xcodegen spec (macOS + iOS targets)
    ├── NeverlightMail/
    │   ├── NeverlightMailApp.swift   ← Window (macOS) / WindowGroup (iOS)
    │   ├── ContentView.swift         ← NavigationSplitView shell + setup/token sheets
    │   ├── Models.swift              ← Swift-native types, PlatformImage typealias
    │   ├── MailState.swift           ← @Observable state + FFI calls + setup flow
    │   ├── MailStore.swift           ← Store logic, lane scheduling, intent dispatch
    │   ├── SetupView.swift           ← Account setup form (both platforms)
    │   ├── SidebarView.swift         ← Folder list + drop targets
    │   ├── MessageListView.swift     ← Message rows + drag + context menu
    │   ├── MessagePreview.swift      ← Header + body + attachments
    │   ├── ComposeView.swift         ← New message / reply / forward sheet
    │   ├── Info.plist
    │   ├── NeverlightMail.entitlements      ← macOS (network + keychain)
    │   ├── NeverlightMail-iOS.entitlements  ← iOS (keychain only)
    │   └── Assets.xcassets/          ← App icon (mac + universal iOS)
    ├── BridgeImport/             ← macOS static lib + bindings
    └── BridgeImport-iOS/         ← iOS static lib + bindings
```

## Sibling Crates (path deps)

| Path (relative to neverlight-mail-ffi/) | What |
|------------------------------------------|------|
| `../../neverlight-mail-core` | Headless JMAP mail engine |
| `../../swift-bridge` | Local fork of swift-bridge |

## Building

### macOS

```bash
just build        # cargo build (release) → copy lib + bindings → xcodegen
just build-debug  # same but debug
just dev          # debug build → xcodegen → launch app
just icon         # generate app icon asset catalog
just xcode-build  # headless xcodebuild (release)
just all          # full pipeline
just clean-cache  # delete SQLite mail cache
```

### iOS

```bash
just build-ios      # cross-compile aarch64-apple-ios → copy → xcodegen
just build-ios-sim  # cross-compile aarch64-apple-ios-sim → copy → xcodegen
```

Then open Xcode, select `NeverlightMail-iOS` scheme, build for device/simulator.

## JMAP Migration — What Changes in the FFI

The FFI bridge (`bridge.rs`) needs to be rewritten from IMAP/SMTP to JMAP. Key changes:

### ID types: u64 → String

| Old (IMAP) | New (JMAP) |
|------------|------------|
| `mailbox_hash: u64` | `mailbox_id: String` |
| `envelope_hash: u64` | `email_id: String` |
| `thread_id: Option<u64>` | `thread_id: Option<String>` |
| `uid: u64` | (removed — JMAP has no UIDs) |

### Session type: FfiImapSession → FfiJmapSession

| Old | New |
|-----|-----|
| `Arc<ImapSession>` + `SmtpConfig` | `JmapClient` (Clone, no Arc needed) |
| `ffi_imap_connect(server, port, user, pass, starttls)` | `ffi_jmap_connect(account_id)` via `JmapSession::connect(&config)` |
| SMTP `send_email(&smtp_config, &email)` | JMAP `submit::send(&client, &SendRequest)` |
| `ImapSession::watch()` stream | `push::listen(&client, &config, callback)` |
| `ImapSession::fetch_folders()` | `mailbox::fetch_all(&client)` |
| `ImapSession::fetch_messages(MailboxHash)` | `email::query_and_get(&client, &mailbox_id, limit, offset)` |
| `ImapSession::fetch_body(EnvelopeHash)` | `email::get_body(&client, &email_id)` |
| `ImapSession::set_flags(envelope, mailbox, ops)` | `email::set_flag(&client, &email_id, &FlagOp)` |
| `ImapSession::move_messages(envelope, src, dest)` | `email::move_to(&client, &email_id, &src_mailbox, &dest_mailbox)` |

### Setup: IMAP fields → JMAP fields

| Old | New |
|-----|-----|
| Server, Port, STARTTLS, SMTP fields | JmapUrl, Username, Token, Email |
| `FieldId::Server`, `FieldId::Port`, etc. | `FieldId::JmapUrl`, `FieldId::Token`, etc. |
| `ffi_store_password`, `ffi_store_smtp_password` | `ffi_store_token` (single JMAP app password) |

### Core API Surface (what the FFI calls)

```rust
// Session
session::JmapSession::connect(&config) -> Result<(JmapSession, JmapClient)>

// Folders
mailbox::fetch_all(&client) -> Result<Vec<Folder>>
mailbox::find_by_role(&folders, "trash") -> Option<String>

// Messages
email::query_and_get(&client, &mailbox_id, limit, offset) -> Result<(Vec<MessageSummary>, QueryResult)>
email::get_body(&client, &email_id) -> Result<(String, String, Vec<AttachmentData>)>
email::set_flag(&client, &email_id, &FlagOp) -> Result<()>
email::move_to(&client, &email_id, &from_mailbox, &to_mailbox) -> Result<()>

// Sending (replaces SMTP)
submit::get_identities(&client) -> Result<Vec<Identity>>
submit::send(&client, &SendRequest) -> Result<String>

// Push (replaces IMAP IDLE)
push::listen(&client, &EventSourceConfig, on_change_callback) -> Result<()>

// Config
config::resolve_all_accounts() -> Result<Vec<AccountConfig>, ConfigNeedsInput>
```

### FlagOp changes

| Old (melib) | New (JMAP) |
|-------------|------------|
| `FlagOp::Set(Flag::SEEN)` | `FlagOp::SetSeen(true)` |
| `FlagOp::UnSet(Flag::SEEN)` | `FlagOp::SetSeen(false)` |
| `FlagOp::Set(Flag::FLAGGED)` | `FlagOp::SetFlagged(true)` |

### Cache calls use string IDs

| Old | New |
|-----|-----|
| `cache.save_messages(account_id, mailbox_hash, msgs)` | `cache.save_messages(account_id, mailbox_id, msgs)` |
| `cache.load_messages(account_id, mailbox_hash, 200, 0)` | `cache.load_messages(account_id, mailbox_id, 200, 0)` |
| `cache.save_body(account_id, envelope_hash, ...)` | `cache.save_body(account_id, email_id, ...)` |

## Key Design Decisions

- **FFI types ≠ core types** — conversion at the boundary, Swift views never see RustString
- **`FfiJmapSession` owns the cache** — transparently caches on every fetch, search queries the cache
- **Flag names as strings across FFI** — avoids bridging FlagOp enum hierarchy
- **`@Observable` (macOS 14+ / iOS 17+)** — single `MailState` class, no Combine
- **`Transferable` for drag-and-drop** — `MessageInfo` is `Codable` with custom UTType
- **Multi-account sessions** — `sessions: [String: FfiJmapSession]`, keyed by account ID
- **Offline-first** — cache loaded first for instant display, JMAP fetch overlays
- **Auto-reconnect** — stale session detected on fetch failure, single-account reconnect
- **Transient status** — action messages ("Message sent", "Moved to X") auto-revert after 3s
- **macOS: Single window** — `Window` scene, Cmd+N replaced to open compose
- **iOS: WindowGroup** — standard iOS app lifecycle
- **Development signing** — Team ID `38HTR6NG9Q`, auto-provisioned certificate
- **No bundled config** — first launch shows setup form, config written to Application Support
- **Setup flow via core** — `ffi_setup_submit` drives `SetupModel` state machine, validates + persists
- **Sentinel error strings** — `SETUP_NEEDED` / `TOKEN_NEEDED:id:user` for structured error handling across the FFI boundary
- **RustString error fix** — `errorMessage()` helper extracts `.toString()` from swift-bridge errors

## State Machine Invariants

- **JMAP TOC is canonical truth** for folder contents. Cached SQLite TOC is only a fast provisional view.
- **TOC reconciliation rule:** when cached and live JMAP TOC differ, apply JMAP results and treat cache as stale.
- **Selection safety rule:** after TOC apply, if `selectedMessage` is missing from canonical TOC, clear `selectedMessage` + `messageBody`.
- **Folder eviction safety rule:** if selected folder cannot be resolved in canonical folder set, clear `selectedFolder`/message viewport immediately and surface error phase.
- **Folder revalidation trigger rule:** selected-folder canonical revalidation runs after any folder snapshot refresh (including mutation/flag aftermath), not only explicit mailbox selection.
- **Action routing rule:** message actions resolve account context from `message.mailboxId`, not from potentially stale UI selection state.
- **Delete/move rule:** JMAP moves are atomic (`Email/set` with mailboxIds patch) — no postcondition verification needed (unlike IMAP MOVE).
- **iOS external-change convergence:** run targeted inbox reconcile on scene `.active` and after push change signals before/with broader refresh.
- **Error surfacing on iOS:** delete/move failures are durable alerts with retry, not transient status-only messages.
- **Intent lane rule:** SwiftUI dispatches mailbox/lifecycle/setup/compose actions via `request*` entrypoints on `MailState`; view code should not spawn ad-hoc async tasks for these operations.
- **Mailbox lanes:** delete/move intents run on a mutation lane; read/star intents run on a flag lane so flag toggles are not serialized behind move/delete work.
- **Stale-apply guard rule:** stale suppression for folder/message/search and operation-level paths is store-owned via typed tickets, not UI-owned raw generation math.

## Cross-Client Architecture Note

This is the third frontend for `neverlight-mail-core`. The same engine powers:
- **neverlight-mail** — COSMIC desktop client (Rust, libcosmic/iced)
- **neverlight-mail-tui** — Terminal client (Rust, ratatui/crossterm)
- **neverlight-mail-macos** — macOS/iOS client (Swift, via FFI bridge)

All three share the same JMAP engine, config files, credential resolution, SQLite cache schema, and JMAP client. The only difference is how they call it: the Rust clients use `neverlight_mail_core::*` directly, the Swift client goes through the `neverlight-mail-ffi` bridge crate.

## Platform Conditionals

Files with `#if os(macOS)` / `#else` / `#endif`:

| File                      | macOS                                                   | iOS                                       |
|---------------------------|---------------------------------------------------------|-------------------------------------------|
| `Models.swift`            | `NSImage`                                               | `UIImage` (via `PlatformImage` typealias) |
| `MailState.swift`         | `import AppKit`, `NSSavePanel`                          | `import UIKit`, share sheet state         |
| `MessagePreview.swift`    | `Image(nsImage:)`                                       | `Image(uiImage:)`                         |
| `ComposeView.swift`       | `NSOpenPanel`                                           | `.fileImporter()` modifier                |
| `NeverlightMailApp.swift` | `Window` + `.commands`                                  | `WindowGroup`                             |
| `ContentView.swift`       | `MailCommands` + `FocusedValues` + `.focusedSceneValue` | (omitted)                                 |

## swift-bridge Patterns

- `#[swift_bridge(swift_repr = "struct")]` → transparent (fields visible to Swift)
- Opaque types → pointer-based, methods in same `extern "Rust"` block
- `async fn -> Result<T, String>` → Swift `async throws`
- `Vec<u8>` return → `RustVec<UInt8>` (use `.as_ptr()` + `.count` for `Data` init)
- `&str` return → `RustStr` (use `.toString()`)
- `Vec<TransparentStruct>` not supported → use opaque list wrappers
- `Vec<String>` does NOT work inside transparent struct fields — use flat args instead
- `Option<u64>` and `Option<String>` work in transparent struct fields
- Multiple opaque types need separate `extern "Rust"` blocks
- **Error rendering:** `RustString` conforms to `Error` but prints type name — use `errorMessage()` to extract `.toString()`
- Build script: `swift_bridge_build::parse_bridges(vec!["src/bridge.rs"]).write_all_concatenated(out_dir, crate_name)`
- The `async` feature provides a global tokio runtime — no manual setup needed

## What to Avoid

- Putting mail logic in Swift — everything routes through the bridge
- Using `Vec<String>` in transparent struct fields
- Editing generated `.xcodeproj` by hand — use `project.yml` + `xcodegen`
- Calling `RustVec.count()` as a method — it's a property (`.count`)
- Bundling credentials or config.json in the app — use the setup flow
- Using `\(error)` directly on FFI errors — always use `errorMessage(error)`
- Protocol abstraction layers — this is JMAP-only, no IMAP fallback
