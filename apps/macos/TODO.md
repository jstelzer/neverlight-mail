# TODO

## Done

- [x] FFI bridge crate with swift-bridge
- [x] Account resolution + JMAP connect
- [x] 3-pane layout (NavigationSplitView)
- [x] Folder list with priority sort + unread badges
- [x] Message list with read/star indicators, thread indent
- [x] Message body fetch + plain text rendering
- [x] Inline attachment previews (images) + save-to-disk
- [x] FTS5 search across cached messages
- [x] Transparent caching (folders, messages, bodies)
- [x] Drag-and-drop messages to folders
- [x] Right-click context menu (delete, move, read/star toggle)
- [x] `move_message` + `set_flag` bridge functions
- [x] App icon asset catalog
- [x] Justfile build automation
- [x] Headless xcodebuild support
- [x] MACOSX_DEPLOYMENT_TARGET alignment (14.0)
- [x] Markdown body rendering (SwiftUI `LocalizedStringKey` markdown)
- [x] Keyboard shortcuts (delete, archive, toggle read/star, refresh)
- [x] Toolbar actions (refresh, delete, read/star toggle)
- [x] Menu bar commands via `FocusedValue` + `Commands`
- [x] Release build as default (`just build` → `cargo build --release`)
- [x] Copy staticlib into BridgeImport (portable linking)
- [x] Resilient `copy-bindings` (`mkdir -p`)
- [x] `icon` won't clobber existing `Contents.json`
- [x] `just dev` fast dev loop (debug build → launch)

- [x] Compose / send email (bridge `send_message` via JMAP EmailSubmission)
- [x] Compose sheet with From/To/Subject/Body
- [x] Reply action (context menu + Cmd+Shift+R)

- [x] Multiple account support (sidebar sections per account, concurrent connect)

- [x] Keychain entitlements (`keychain-access-groups` in entitlements + project.yml)
- [x] Offline mode: cache-first folder + message loading, graceful fallback

- [x] Auto-mark read after 5 seconds of previewing (cancels on message change); the wait is a setting (#325)
- [x] Sidebar unread badges update on read/delete/move/auto-read

- [x] Background refresh (2-minute periodic timer, starts after connect)
- [x] Forward email action (context menu + Cmd+Shift+F, quotes body)
- [x] Attachment compose (file picker, attachment bar, `send_message_with_attachments` bridge)

- [x] iOS target (shared SwiftUI, platform conditionals, sideloadable)
- [x] Rust cross-compilation for aarch64-apple-ios + aarch64-apple-ios-sim
- [x] `#if os()` guards for AppKit/UIKit APIs (Models, MailState, MessagePreview, ComposeView, App, ContentView)
- [x] iOS entitlements (keychain only, no App Sandbox network client)
- [x] BridgeImport-iOS directory + bridging header
- [x] project.yml iOS target (NeverlightMail-iOS, no `-lresolv`)
- [x] Justfile iOS recipes (`build-ios`, `build-ios-sim`)
- [x] Universal app icon (iOS 17+ single 1024x1024)
- [x] Account setup flow: sign in (`ffi_setup_verify`), confirm, save (`ffi_setup_save`), core `setup` (#128)
- [x] Token prompt via `ffi_store_token`
- [x] SetupView.swift — full account setup form (works on both platforms)
- [x] RustString error rendering fix (`errorMessage()` helper)
- [x] Pull-to-refresh on iOS (`.refreshable` on message list)
- [x] iOS toolbar actions (compose, refresh on message list; reply, forward, read/star, delete on detail)
- [x] BGAppRefreshTask for iOS background refresh + badge count
- [x] Local notifications on new mail (unread delta detection)
- [x] Notification permission request on first connect
- [x] Switched FFI deps from path to crates.io (`neverlight-mail-core`, `swift-bridge`)
- [x] GitHub Actions CI (macOS + iOS builds on push to main)

## Someday / Maybe

- [ ] iOS share sheet for saving attachments (wired but untested)
- [ ] APNs relay server for near-realtime push (separate project, probably never)
