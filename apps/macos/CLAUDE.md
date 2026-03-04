# Claude Context: neverlight-mail-macos

**Last Updated:** 2026-03-03

## What This Is

macOS + iOS SwiftUI frontend for the shared Rust mail engine (`neverlight-mail-core`). Swift is a thin UI shell — all mail logic, credential storage, MIME rendering, and caching live in Rust. Both platforms share the same Swift source with `#if os()` conditionals.

## Repo Layout

```
neverlight-mail-macos/
├── README.md
├── TODO.md
├── CLAUDE.md                   ← this file
├── justfile                    ← build automation (macOS + iOS)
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
    │   ├── ContentView.swift         ← NavigationSplitView shell + setup/password sheets
    │   ├── Models.swift              ← Swift-native types, PlatformImage typealias
    │   ├── MailState.swift           ← @Observable state + FFI calls + setup flow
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
| `../../neverlight-mail-core` | Headless mail engine |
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

## FFI Bridge — Current State

Functions bridged on `FfiImapSession`, all `Result<T, String>`:

| Function                        | Swift Signature                                                                    | Notes                                      |
|---------------------------------|------------------------------------------------------------------------------------|--------------------------------------------|
| `ffi_resolve_accounts`          | `() throws -> FfiAccountList`                                                      | Config + keychain                          |
| `ffi_connect_account`           | `(String) async throws -> FfiImapSession`                                          | By account ID                              |
| `ffi_setup_submit`              | `(12 fields) throws`                                                               | Drives core SetupModel for new accounts    |
| `ffi_store_password`            | `(String, String, String) throws`                                                  | Store IMAP password in keychain            |
| `ffi_store_smtp_password`       | `(String, String) throws`                                                          | Store SMTP password in keychain            |
| `fetch_folders`                 | `async throws -> FfiFolderList`                                                    | Caches to SQLite                           |
| `fetch_messages`                | `(UInt64) async throws -> FfiMessageList`                                          | Caches to SQLite                           |
| `fetch_body`                    | `(UInt64) async throws -> FfiBodyResult`                                           | Opaque, with attachment accessors          |
| `search`                        | `(String) async throws -> FfiMessageList`                                          | FTS5 on cached data                        |
| `move_message`                  | `(UInt64, UInt64, UInt64) async throws`                                            | envelope, source, dest                     |
| `set_flag`                      | `(UInt64, UInt64, String, Bool) async throws`                                      | Flag names: seen, flagged, deleted         |
| `send_message`                  | `(String, String, String, String?, String?) async throws`                          | to, subject, body, in_reply_to, references |
| `sender_address`                | `() -> String`                                                                     | From account's email_addresses             |
| `send_message_with_attachments` | `(String, String, String, String?, String?, &FfiOutgoingAttachments) async throws` | With file attachments                      |
| `load_cached_folders`           | `async throws -> FfiFolderList`                                                    | SQLite cache, instant display              |
| `load_cached_messages`          | `(UInt64) async throws -> FfiMessageList`                                          | SQLite cache, 200 msg limit                |

Free function: `ffi_new_attachments() -> FfiOutgoingAttachments` (opaque, mutable — call `.add(filename, mimeType, data)` to populate)

**Transparent structs:** `FfiFolder`, `FfiMessageSummary`, `FfiAttachmentInfo`, `FfiAccountInfo`

**Opaque types:** `FfiImapSession` (holds `Arc<ImapSession>` + `CacheHandle` + `SmtpConfig`), `FfiFolderList`, `FfiMessageList`, `FfiAccountList`, `FfiBodyResult`

`FfiBodyResult` accessors: `body_markdown()`, `body_plain()`, `attachment_count()`, `attachment_info_at()`, `attachment_bytes_at() -> Vec<u8>`

## Key Design Decisions

- **FFI types ≠ core types** — conversion at the boundary, Swift views never see RustString
- **`FfiImapSession` owns the cache** — transparently caches on every fetch, search queries the cache
- **Flag names as strings** — avoids bridging melib's Flag/FlagOp enum hierarchy
- **`MessageInfo.id` is composite** — `"\(mailboxHash)-\(envelopeHash)-\(uid)"` to avoid duplicate IDs
- **`@Observable` (macOS 14+ / iOS 17+)** — single `MailState` class, no Combine
- **`Transferable` for drag-and-drop** — `MessageInfo` is `Codable` with custom UTType
- **Multi-account sessions** — `sessions: [String: FfiImapSession]`, keyed by account ID
- **Offline-first** — cache loaded first for instant display, live fetch overlays
- **Auto-reconnect** — stale session detected on fetch failure, single-account reconnect
- **Transient status** — action messages ("Message sent", "Moved to X") auto-revert after 3s
- **macOS: Single window** — `Window` scene, Cmd+N replaced to open compose
- **iOS: WindowGroup** — standard iOS app lifecycle
- **Development signing** — Team ID `38HTR6NG9Q`, auto-provisioned certificate
- **No bundled config** — first launch shows setup form, config written to Application Support
- **Setup flow via core** — `ffi_setup_submit` drives `SetupModel` state machine, validates + persists
- **Sentinel error strings** — `SETUP_NEEDED` / `PASSWORD_NEEDED:id:user:server` for structured error handling across the FFI boundary
- **RustString error fix** — `errorMessage()` helper extracts `.toString()` from swift-bridge errors

## State Machine Invariants (2026-03-03)

- **IMAP TOC is canonical truth** for folder contents. Cached SQLite TOC is only a fast provisional view.
- **TOC reconciliation rule:** when cached and live IMAP TOC differ, apply IMAP results and treat cache as stale.
- **Selection safety rule:** after TOC apply, if `selectedMessage` is missing from canonical TOC, clear `selectedMessage` + `messageBody`.
- **Folder eviction safety rule:** if selected folder cannot be resolved in canonical folder set, clear `selectedFolder`/message viewport immediately and surface error phase.
- **Folder revalidation trigger rule:** selected-folder canonical revalidation runs after any folder snapshot refresh (including mutation/flag aftermath), not only explicit mailbox selection.
- **Action routing rule:** message actions resolve account context from `message.mailboxHash`, not from potentially stale UI selection state.
- **Delete/move postcondition rule:** after success, re-fetch source TOC and verify the message is absent; if still present, refresh/reconcile immediately and surface an actionable error.
- **iOS external-change convergence:** run targeted inbox reconcile on scene `.active` and after IDLE change signals before/with broader refresh.
- **Error surfacing on iOS:** delete/move failures and postcondition failures are durable alerts with retry, not transient status-only messages.
- **Intent lane rule:** SwiftUI dispatches mailbox/lifecycle/setup/compose actions via `request*` entrypoints on `MailState`; view code should not spawn ad-hoc async tasks for these operations.
- **Mailbox lanes:** delete/move intents run on a mutation lane; read/star intents run on a flag lane so flag toggles are not serialized behind move/delete work.
- **Stale-apply guard rule:** stale suppression for folder/message/search and operation-level paths is store-owned via typed tickets, not UI-owned raw generation math.
- **Mailbox intent scheduling rule:** folder/message/search/refresh latest-intent task scheduling (cancel previous, run newest) is store-owned in `MailStore`.
- **Lifecycle intent scheduling rule:** scene/setup/password/reconnect/compose-send/diagnostics latest-intent task scheduling (cancel previous, run newest per intent) is store-owned in `MailStore`.
- **iOS attachment export rule:** attachments are staged to app temp files and exported via `UIActivityViewController`; diagnostics surface share readiness/error.
- **Refresh watchdog rule:** refresh operations longer than threshold emit `stuck` diagnostics event and increment counters.
- **Refresh lane sequencing rule:** refresh completion counting is store-owned (`MailStore` lane snapshot), so waiters do not depend on UI-local completion state.

## Cross-Client Architecture Note (2026-03-04)

- Treat mailbox domain state as **single-owner serialized state** (Swift actor, or single-threaded event loop in Linux/TUI).
- Keep lanes explicit (`folder`, `message`, `search`, `refresh`, `mutation`, `flag`) with one in-flight operation and stale-result suppression per lane.
- Keep UI/renderers as projection layers only: they dispatch intents and render immutable snapshots; they do not directly mutate canonical TOC state.
- Preserve the canonical rule across clients: **IMAP TOC trumps SQLite TOC** when drift is detected.
- Keep the cross-client contract implementation-neutral: no Swift/FFI assumptions are required for Linux/TUI clients using `neverlight-mail-core` directly.

### Regression Checklist (Mailbox/Notification)

Run this after any `MailState`/`MailStore` change:

1. **Delete in iOS preview toolbar** removes message immediately from list.
2. **Concurrent external delete** (Mail.app/other client) disappears after app foreground or idle-triggered refresh.
3. **Cached-vs-live mismatch** resolves to live IMAP TOC (no stale rows remain).
4. **Selected message eviction** clears preview/body when message is removed from canonical TOC.
5. **Move/Delete postcondition failure path** shows actionable iOS alert and retry flow.
6. **Unread counts** stay non-negative and track source/destination mailbox changes.
7. **Lifecycle path**: background → active does not resurrect deleted messages.
8. **Build gates** all pass:
   - `just xcode-build-debug`
   - `just xcode-build-ios-sim`
   - `just xcode-build-ios`
   - `just xcode-test-debug`
   - `just xcode-test-tsan-debug`
9. **iOS attachment export** from message preview opens share sheet and exports the selected file with expected filename.
10. **Refresh watchdog diagnostics**: forcing long refresh shows stuck counter/event, then clears stuck state on completion.

### iOS Manual QA (Device)

Run these on physical iPhone before shipping iOS behavior changes:

1. **Attachment export**
   - Open message with attachment, tap `Save…`
   - Confirm share sheet appears
   - Save to Files / another target and verify filename + bytes are correct
2. **Delete/move action confirmation**
   - Delete a message from preview toolbar
   - Confirm row disappears and does not reappear after foreground/background cycle
3. **External-change convergence**
   - Delete message from another IMAP client
   - Foreground app and confirm inbox TOC converges to IMAP reality
4. **Diagnostics sanity**
   - Open diagnostics panel
   - Confirm `Refresh Stuck` returns to `false` after normal refresh
   - On iOS, confirm share diagnostics do not show stale error after successful export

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

## Version Pinning (Critical)

melib 0.8's imap feature requires pinned versions:
- `imap-codec = 2.0.0-alpha.4`
- `imap-types = 2.0.0-alpha.4`

Re-pin after `cargo update`: `just repin`

## swift-bridge Patterns

- `#[swift_bridge(swift_repr = "struct")]` → transparent (fields visible to Swift)
- Opaque types → pointer-based, methods in same `extern "Rust"` block
- `async fn -> Result<T, String>` → Swift `async throws`
- `Vec<u8>` return → `RustVec<UInt8>` (use `.as_ptr()` + `.count` for `Data` init)
- `&str` return → `RustStr` (use `.toString()`)
- `Vec<TransparentStruct>` not supported → use opaque list wrappers
- Multiple opaque types need separate `extern "Rust"` blocks
- **Error rendering:** `RustString` conforms to `Error` but prints type name — use `errorMessage()` to extract `.toString()`

## What to Avoid

- Running `cargo update` without `just repin`
- Putting mail logic in Swift — everything routes through the bridge
- Using `Vec<String>` in transparent struct fields
- Editing generated `.xcodeproj` by hand — use `project.yml` + `xcodegen`
- Calling `RustVec.count()` as a method — it's a property (`.count`)
- Bundling credentials or config.json in the app — use the setup flow
- Using `\(error)` directly on FFI errors — always use `errorMessage(error)`
