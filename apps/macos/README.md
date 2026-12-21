# neverlight-mail-macos

macOS + iOS SwiftUI frontend for [neverlight-mail-core](../../crates/core). Native Apple UI powered by the shared Rust mail engine.

## Features

- **3-pane layout** — sidebar / message list / preview (NavigationSplitView)
- **Multi-account** — concurrent connect, sidebar sections per account
- **Compose & send** — new message, reply, forward with attachment support; To, Cc and Bcc (blind copies: delivered, never shown to the others; your Sent copy keeps them), each suggesting contacts
- **Folder management** — sorted sidebar with unread badges, folder icons
- **Message browsing** — newest-first, read/star indicators, thread indentation
- **Message body** — markdown rendering with full MIME parsing
- **Show Original** — a message's own HTML, with nothing in it reaching the network until you choose Load Remote Content
- **Trusted senders** — a message's Trust Sender menu (under it, and in its original) lets that address's messages show as their original by themselves, with or without remote content. They do only when your mail server confirms who sent the message (DMARC), on a provider whose own check can be told from a sender's (Fastmail for now); otherwise the text shows, and why. Show as Text switches one message back. Each account's list is in Settings, this device's own. How it decides, and its limits: [Trusted senders](../../docs/trusted-senders.md)
- **Inline attachments** — image previews, save-to-disk for all types
- **Search** — typing searches the cache (subject, sender, To, Cc, body); Return asks each server too, and its hits merge in, one row per conversation, with what matched in bold. Operators: `from:` `to:` `cc:` `subject:` `in:` (`in:all`: every account) `is:unread` `is:read` `is:starred` `has:attachment` `before:` `after:` (a local day), `-` to exclude, quotes for a phrase. The scope bar picks the order (Newest, Oldest, Best Match). When nothing matches, it offers a corrected search ("did you mean")
- **Mail links** — a `mailto:` link opens compose with its recipients, subject and text, from another app (the app registers for `mailto:`; on the Mac, Settings → Reading → Make Neverlight Mail the Default, which macOS confirms with you) or followed in a message. Nothing is sent until you send it. The link only fills compose: it can't change your sender, attach files or reach anything, and the status names any blind copies (Bcc) it adds and says what it left out (fields other than recipients, subject and text). A message you're writing is kept: the link opens when you close it. On iPhone and iPad the app can't be the default email app yet (that needs Apple's approval, #330)
- **Drag and drop** — drag conversations onto folders to move them
- **Several at once** (Mac) — ⇧-click, ⌘-click or ⌘A select several conversations; drag, move, delete, archive, star or mark them together. Selecting several marks nothing read
- **Context menu** — right-click for delete, move, read/star toggle, reply, forward
- **Folders** — right-click a folder to add one in it, rename it or delete it (its mail moves to Trash); the account header's button adds a top-level one
- **Keyboard shortcuts** — in the menus: ⌘N compose, ⌘R refresh, ⌥⌘↓ / ⌥⌘↑ next / previous, ⌘⌫ delete (or Delete in the list), ⌘E archive, ⌘U read, ⇧⌘S star, ⇧⌘R reply, ⌥⇧⌘R reply all, ⇧⌘F forward
- **Transparent caching** — offline-first with cache fallback, background refresh
- **Auto-reply** — the account's vacation response: on or off, the first day away and the day back, subject and text. The reply button in the account's sidebar header opens it (only where the server offers one: on Fastmail, a browser sign-in); while it's on, a row under the account says so
- **Masked Email** (Fastmail) — a message sent to one of your masked addresses says which site it was made for, with Manage…. The masks button in the account's sidebar header opens the list: **New Address** makes one for a site (example.com, or the sign-up page's address) with an optional note and copies it, ready to paste into the sign-up form; each address has Copy, Disable (its mail goes to Trash) or Enable, and Delete (its mail bounces; asks first). An account signed in with the browser before this version is offered a new sign-in there; mail keeps working either way
- **Contacts** — typing in To or Cc lists the contacts whose address, or a word of whose name, starts with what you typed; click one, or Return for the first, to fill it in. They come from every address book the account's server offers (on Fastmail, yours and your organization's shared one). The person button in the account's sidebar header lists them, names and addresses, to search and write to. Only names and addresses are kept
- **Auto-mark read** — marks an opened conversation read after 5 seconds of viewing; Settings → Reading changes that (immediately, after 2 or 10 seconds, or never), for this device only
- **Auto-reconnect** — re-establishes stale JMAP sessions transparently
- **Account setup** — built-in setup form on first launch, credentials stored in keychain
- **iOS support** — same codebase, sideloadable to iPhone/iPad, pull-to-refresh, bottom toolbar
- **Push notifications** — JMAP EventSource SSE for realtime change detection, polling fallback
- **Background refresh** — iOS BGAppRefreshTask for background new-mail checks
- **New mail notifications** — local notifications on unread count increase, badge updates
- **CI** — GitHub Actions builds both macOS and iOS on every push

## Architecture

```
neverlight-mail-core    (crates.io — JMAP, MIME, cache, keyring)
        │
   swift-bridge         (crates.io — Rust↔Swift codegen, no C middleman)
        │
neverlight-mail-ffi     (this repo — bridge crate, staticlib + generated bindings)
        │
NeverlightMail          (this repo — SwiftUI app, macOS + iOS targets)
```

**Rust owns:** JMAP, MIME parsing, HTML sanitization, SQLite cache, credential storage, search, account setup.
**Swift owns:** UI rendering, platform integration, drag-and-drop, platform look-and-feel.

The core engine and bridge tooling are published crates. This repo is fully self-contained — no sibling checkouts needed.

## Building

Requires: Rust toolchain, [just](https://github.com/casey/just), [xcodegen](https://github.com/yonaskolb/XcodeGen), Xcode 15+.

### macOS

```bash
# Full prep: build Rust FFI → generate Xcode project (it links the library in target/)
just build

# Generate app icon from source image
just icon

# Then open in Xcode and Build & Run
open NeverlightMail/NeverlightMail.xcodeproj

# Or headless build (ad-hoc signed)
just xcode-build
```

### iOS

The Rust bridge is built from the command line; deployment goes through Xcode.

**First-time setup:**

```bash
# Install cross-compilation targets (once)
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
```

**Build and deploy to device:**

```bash
# Cross-compile the Rust static library + regenerate Xcode project
just build-ios
```

Then in Xcode:
1. Open `NeverlightMail/NeverlightMail.xcodeproj`
2. Select the **NeverlightMail-iOS** scheme (dropdown, top left)
3. Select your connected iPhone as the destination
4. Build & Run (Cmd+R)
5. First launch on device: Settings > General > VPN & Device Management > trust the dev certificate

On first app launch you'll get the account setup form — fill in JMAP details, credentials go straight to the iOS Keychain.

**Build for simulator instead:**

```bash
just build-ios-sim
```

Then select a simulator destination in Xcode and Build & Run.

**Re-signing after 7 days (free Apple ID):**

Free developer profiles expire after 7 days. When the app stops launching on your phone:

1. Connect the phone
2. `just build-ios` (only needed if Rust code changed — otherwise skip)
3. Build & Run from Xcode — it generates a fresh 7-day profile automatically
4. No need to re-enter account credentials; the Keychain and config persist across re-signs

A paid Apple Developer account ($99/yr) gives 1-year profiles if the weekly cycle gets old.

### Just Recipes

| Recipe              | What                                                              |
|---------------------|-------------------------------------------------------------------|
| `just build`        | Rust FFI (release) → xcodegen (default)                           |
| `just build-debug`  | Same but debug Rust build                                         |
| `just dev`          | Debug build → xcodegen → launch app                               |
| `just build-ios`    | Cross-compile for iOS device → xcodegen                           |
| `just build-ios-sim`| Cross-compile for iOS simulator → xcodegen                        |
| `just icon`         | Generate app icon asset catalog from `images/neverlight-mail.png` |
| `just xcode-build`  | Headless `xcodebuild` (release)                                   |
| `just all`          | Full pipeline: build + icon + xcode-build                         |
| `just check`        | Fast `cargo check` (no linking)                                   |
| `just clean`        | Clean Rust + Xcode artifacts                                      |
| `just clean-cache`  | Delete the SQLite mail cache                                      |


## FFI Bridge

The bridge exposes these operations to Swift:

| Category    | Functions                                                             |
|-------------|-----------------------------------------------------------------------|
| **Setup**   | `ffi_setup_verify`, `ffi_setup_verify_oauth`, `ffi_setup_save`, `ffi_store_token` |
| **Connect** | `ffi_resolve_accounts`, `ffi_connect_account`                         |
| **Read**    | `fetch_folders`, `fetch_messages`, `fetch_body`, `search_cache`, `search_server` |
| **Cache**   | `load_cached_folders`, `load_cached_messages`                         |
| **Mutate**  | `move_message`, `set_flag`                                            |
| **Send**    | `send_message`, `send_message_with_attachments`                       |
| **Push**    | `FfiPushWaiter` (JMAP EventSource SSE, every account)                 |

All async, all `Result<T, String>` → Swift `async throws`.

## Multi-Platform

One Rust engine, four interfaces:

```
neverlight-mail-core (crates.io)
├── neverlight-mail         COSMIC desktop (Linux)
├── neverlight-mail-tui     ratatui terminal client
└── neverlight-mail-macos   SwiftUI macOS + iOS (this repo)
```

Every frontend is a thin UI shell. All mail logic, credential storage, MIME rendering, caching, and search live in the shared Rust core.
## On AI-Assisted Development

This library was built by a human and a rotating cast of LLMs — primarily
Claude (Anthropic), affectionately referred to as the Chaos Goblins.

Here's what that actually means in practice:

**The human** ([@jstelzer](https://github.com/jstelzer)) drives architecture,
reads the RFCs, makes design calls, and owns every line that ships. He decided
this crate should exist, what it should and shouldn't do, and how the layers
fit together across four repositories and three platforms. He cold-emailed the
spec's co-author to make sure he was reading it right. None of that is
automatable.

**The goblins** accelerate. We draft implementations from spec descriptions,
catch type mismatches across crate boundaries, propagate breaking changes
through consumer code, and occasionally get told "this isn't rocket surgery"
when we overcomplicate things. Fair.

What we *don't* do: make design decisions, choose dependencies, decide what
gets published, or write code the human hasn't reviewed and understood. Every
commit is his. We're the pair programmer that doesn't need coffee but also
doesn't remember yesterday's session.

**Why say this out loud?**

Because "AI-generated code" has become a scare phrase, and "I used AI" has
become a boast, and neither is honest about what the work actually looks like.
The work looks like this: a person who knows what they're building, working
with a tool that's fast at the mechanical parts. The architecture is human. The
velocity is collaborative. The license is open so you can judge the output on
its own merits.

If you're evaluating this code: read it. It either implements the spec
correctly or it doesn't. How it got typed is the least interesting question
you could ask.


## License

MIT OR Apache-2.0
