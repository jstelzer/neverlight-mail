# Claude Context: neverlight-mail-macos

**Last Updated:** 2026-03-01

## What This Is

macOS SwiftUI frontend for the shared Rust mail engine (`neverlight-mail-core`). Swift is a thin UI shell — all mail logic, credential storage, MIME rendering, and caching live in Rust.

## Repo Layout

```
neverlight-mail-macos/
├── README.md
├── TODO.md                     ← actionable items, check on resume
├── CLAUDE.md                   ← this file
├── neverlight-mail-ffi/        ← Rust→Swift bridge crate
│   ├── Cargo.toml              ← staticlib, path deps to core + swift-bridge
│   ├── build.rs                ← generates Swift/C into ./generated/
│   ├── bridging-header.h       ← includes generated C header for Xcode
│   ├── .gitignore              ← ignores generated/ and target/
│   ├── src/
│   │   ├── lib.rs              ← mod bridge;
│   │   └── bridge.rs           ← #[swift_bridge::bridge] module
│   └── generated/              ← build output (gitignored)
│       ├── SwiftBridgeCore.swift
│       ├── SwiftBridgeCore.h
│       └── neverlight-mail-ffi/
│           ├── neverlight-mail-ffi.swift
│           └── neverlight-mail-ffi.h
└── NeverlightMail/             ← Xcode project (SwiftUI app)
    ├── project.yml             ← xcodegen spec (generates .xcodeproj)
    ├── NeverlightMail.xcodeproj/  ← generated, do not edit by hand
    ├── NeverlightMail/
    │   ├── NeverlightMailApp.swift
    │   ├── ContentView.swift
    │   └── NeverlightMail.entitlements
    └── BridgeImport/           ← copies of generated Swift + bridging header
        ├── bridging-header.h   ← includes SwiftBridgeCore.h + ffi .h
        ├── SwiftBridgeCore.swift
        └── neverlight-mail-ffi.swift
```

## Sibling Crates (path deps from Cargo.toml)

All siblings live at `../../` relative to `neverlight-mail-ffi/`:

| Path | What |
|------|------|
| `../../neverlight-mail-core` | Headless mail engine (IMAP, SMTP, cache, keyring, models) |
| `../../swift-bridge` | Local fork of swift-bridge (Rust↔Swift codegen) |

## FFI Bridge — Current State (PoC)

Functions bridged, all returning `Result<T, String>`:

| Function | Swift Signature | Notes |
|----------|----------------|-------|
| `ffi_imap_connect` | `(String, UInt16, String, String, Bool) async throws -> FfiImapSession` | Explicit credentials |
| `ffi_resolve_accounts` | `() throws -> FfiAccountList` | Reads config file + keychain |
| `ffi_connect_account` | `(String) async throws -> FfiImapSession` | Connect by account ID |
| `FfiImapSession.fetch_folders()` | `async throws -> FfiFolderList` | Returns opaque list |
| `FfiImapSession.fetch_messages(_:)` | `(UInt64) async throws -> FfiMessageList` | `mailbox_hash` as plain u64 |

**Transparent structs** (fields visible to Swift):
- `FfiFolder` — 5 fields: name, path, unread_count, total_count, mailbox_hash
- `FfiMessageSummary` — 16 fields including `Option<u64>` and `Option<String>`
- `FfiAccountInfo` — 5 fields: id, label, imap_server, username, email

**Opaque types** (accessed via methods):
- `FfiImapSession` — wraps `Arc<ImapSession>` internally
- `FfiFolderList` — `folder_count()`, `folder_at(index)` → `Option<FfiFolder>`
- `FfiMessageList` — `message_count()`, `message_at(index)` → `Option<FfiMessageSummary>`
- `FfiAccountList` — `account_count()`, `account_at(index)` → `Option<FfiAccountInfo>`

## Key Design Decisions

### Separate FFI types from core types
`FfiFolder` != `models::Folder`. Bridge types are the stable API surface; core types can evolve independently. Conversion happens in `bridge.rs` impl methods.

### Flat connect args (no config struct)
`ffi_imap_connect` takes 5 scalar args instead of a config struct. This avoids `Vec<String>` inside transparent structs (not supported by swift-bridge for struct fields). The `email_addresses` field from `Config` is set to empty — not needed for IMAP connect.

### MailboxHash/EnvelopeHash as plain u64
Core already stores these as `u64` in model structs. No melib types leak across the boundary.

### No manual tokio runtime
swift-bridge's `async` feature provides a global multi-threaded runtime automatically via `ASYNC_RUNTIME`.

### Credential storage
Rust owns credential logic via the `keyring` crate. On macOS this uses native Keychain (the `apple-native` feature is enabled in core's Cargo.toml). The Xcode project will need Keychain entitlements — see TODO.md.

## Version Pinning (Critical)

melib 0.8's `imap` feature depends on `imap-codec` and `imap-types`. Newer alpha versions break compilation (missing `modifiers` field).

**The FFI crate's lockfile pins:**
- `imap-codec = 2.0.0-alpha.4`
- `imap-types = 2.0.0-alpha.4`

If the lockfile drifts (e.g. after `cargo update`), re-pin:
```bash
cargo update -p imap-codec --precise 2.0.0-alpha.4
cargo update -p imap-types --precise 2.0.0-alpha.4
```

## Building

```bash
cd neverlight-mail-ffi
cargo build        # produces target/debug/libneverlight_mail_ffi.a + generated/
cargo check        # fast type-check, no linking
```

Build output:
- `target/debug/libneverlight_mail_ffi.a` — static library for Xcode linking
- `generated/neverlight-mail-ffi/neverlight-mail-ffi.swift` — generated Swift bindings
- `generated/neverlight-mail-ffi/neverlight-mail-ffi.h` — generated C header

## Xcode Project

Generated via xcodegen (`project.yml`). After `cargo build` in the FFI crate:

```bash
# Copy regenerated bindings (not symlinked — Xcode doesn't follow symlinks reliably)
cp neverlight-mail-ffi/generated/neverlight-mail-ffi/neverlight-mail-ffi.swift NeverlightMail/BridgeImport/
cp neverlight-mail-ffi/generated/SwiftBridgeCore.swift NeverlightMail/BridgeImport/

# Regenerate xcodeproj if project.yml changed
cd NeverlightMail && xcodegen generate
```

**Bridging header** must include `SwiftBridgeCore.h` before the crate-specific header (defines `__private__OptionU64` etc.).

**Signing:** Uses ad-hoc signing (`CODE_SIGN_IDENTITY: "-"`) for development. No sandbox for PoC (sandbox requires proper provisioning).

**Linked frameworks:** Security.framework, SystemConfiguration.framework, libresolv.

## What's Not Done Yet

See `TODO.md` for the full list. Key items:
- Round-trip test: open NeverlightMail.xcodeproj → Build & Run → click Connect → verify folders appear
- Additional bridge functions: `fetch_body`, `set_flags`, `move_messages`, `CacheHandle`, `send_email`

## swift-bridge Patterns Worth Knowing

- `#[swift_bridge(swift_repr = "struct")]` makes fields visible to Swift (transparent)
- Opaque types (`extern "Rust" { type Foo; }`) are passed by pointer, methods declared in the same block
- `async fn -> Result<T, String>` generates Swift `async throws` with untyped `Error`
- `Vec<TransparentStruct>` does NOT work across the Swift boundary — use opaque list wrappers with `count()`/`at(index)` accessors instead
- Multiple opaque types with `&self` methods need separate `extern "Rust"` blocks (swift-bridge can't disambiguate otherwise)
- `Option<u64>` and `Option<String>` work in transparent struct fields
- Build script uses `swift_bridge_build::parse_bridges(vec!["src/bridge.rs"]).write_all_concatenated(out_dir, crate_name)`

## What to Avoid

- Running `cargo update` without verifying imap-codec/imap-types pins
- Putting mail logic in Swift — everything routes through the bridge to core
- Using `Vec<String>` inside transparent struct fields (not supported by swift-bridge)
- Leaking melib types across the FFI boundary — convert to plain scalars/strings
