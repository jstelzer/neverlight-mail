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

## Next

- [ ] Markdown body rendering (data available, need SwiftUI markdown view)
- [ ] Compose / send email (bridge `send_email` via lettre SMTP)
- [ ] Multiple account support in UI (sidebar sections per account)
- [ ] Keychain entitlements (`com.apple.security.keychain-access-groups`)
- [ ] Offline mode: load from cache first, fetch in background
- [ ] Keyboard shortcuts (delete, archive, reply, forward)
- [ ] Toolbar actions (compose, refresh, archive)
- [ ] iOS target (shared SwiftUI, add APNS)
