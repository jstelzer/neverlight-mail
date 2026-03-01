# TODO

## Done

- [x] FFI bridge crate with swift-bridge
- [x] Account resolution + IMAP connect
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

- [x] Compose / send email (bridge `send_message` via lettre SMTP)
- [x] Compose sheet with From/To/Subject/Body
- [x] Reply action (context menu + Cmd+Shift+R)

- [x] Multiple account support (sidebar sections per account, concurrent connect)

- [x] Keychain entitlements (`keychain-access-groups` in entitlements + project.yml)
- [x] Offline mode: cache-first folder + message loading, graceful fallback

- [x] Auto-mark read after 5 seconds of previewing (cancels on message change)
- [x] Sidebar unread badges update on read/delete/move/auto-read

- [x] Background refresh (2-minute periodic timer, starts after connect)
- [x] Forward email action (context menu + Cmd+Shift+F, quotes body)
- [x] Attachment compose (file picker, attachment bar, `send_message_with_attachments` bridge)

## Next

- [ ] iOS target (shared SwiftUI, add APNS)
