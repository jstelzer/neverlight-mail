# TODO

## Credentials / Keychain

- [x] Enable `apple-native` feature on `keyring` in neverlight-mail-core
- [ ] Add Keychain entitlements to Xcode project (`com.apple.security.keychain-access-groups`)
  - Without this, Keychain calls from the Rust staticlib will be denied at runtime
  - This is an Xcode-side checkbox, not a Rust problem
- [ ] If targeting iOS later: verify Keychain access group consistency across app/extension containers

## FFI Bridge (neverlight-mail-ffi)

- [x] PoC bridge crate: `ffi_imap_connect`, `fetch_folders`, `fetch_messages`
- [ ] Xcode project setup — link the `.a` staticlib, import generated Swift/headers
- [ ] Test round-trip: SwiftUI → bridge → core → IMAP server → back
- [ ] Pin `imap-codec`/`imap-types` to `2.0.0-alpha.4` in any new workspace lockfile (melib 0.8 compat)

## Future Bridge Functions (post-PoC)

- [ ] `fetch_body` — returns `(String, String, Vec<AttachmentData>)`, needs wrapper struct
- [ ] `set_flags` / `move_messages` — mutation operations
- [ ] `CacheHandle` — second opaque type for offline cache
- [ ] `send_email` — SMTP via lettre
- [ ] Config resolution / account management
