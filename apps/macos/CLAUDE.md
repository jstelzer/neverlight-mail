# Claude Context: neverlight-mail-macos

**Last Updated:** 2026-03-08

## What This Is

macOS + iOS SwiftUI frontend for the shared Rust mail engine (`neverlight-mail-core`). Swift is a thin UI shell — all mail logic, credential storage, MIME rendering, and caching live in Rust. Both platforms share the same Swift source with `#if os()` conditionals.

**This is a JMAP-only client.** No IMAP, no SMTP, no melib. Sending uses JMAP `EmailSubmission/set`, not SMTP. Push uses JMAP EventSource SSE, not IMAP IDLE.

## Read First

- `docs/code-conventions.md` (repo root) — Code style, state modeling, error handling. **You must follow this.** Shared across the workspace; has a Swift section: enums over boolean flags, `let-else` over nested `if let`, no `#[allow(...)]` without discussion, warnings are errors.
- `crates/core/CLAUDE.md` — Engine architecture, JMAP design rationale.

## Repo Layout

```
apps/macos/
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
    │   ├── ContentView.swift         ← NavigationSplitView shell + setup/token sheets
    │   ├── Models.swift              ← Swift-native types, PlatformImage typealias
    │   ├── MailState.swift           ← @Observable state + FFI calls + setup flow
    │   ├── MailStore.swift           ← Store logic, lane scheduling, intent dispatch
    │   ├── SetupView.swift           ← Account setup form (both platforms)
    │   ├── AccountSettingsView.swift ← Settings: edit/remove accounts (Cmd+, / iOS sheet)
    │   ├── SidebarView.swift         ← Folder list + drop targets
    │   ├── MessageListView.swift     ← Message rows + drag + context menu
    │   ├── MessagePreview.swift      ← Header + body + attachments
    │   ├── ComposeView.swift         ← New message / reply / forward sheet
    │   ├── Info.plist
    │   ├── NeverlightMail.entitlements      ← macOS (network + keychain)
    │   ├── NeverlightMail-iOS.entitlements  ← iOS (keychain only)
    │   └── Assets.xcassets/          ← App icon (mac + universal iOS)
    ├── BridgeImport/             ← macOS bridging header (includes generated/'s C headers)
    └── BridgeImport-iOS/         ← iOS bridging header
```

## Workspace Crates

`neverlight-mail-ffi` is a member of the root Cargo workspace and depends on `neverlight-mail-core` and `neverlight-mail-oauth` (`crates/`) via `workspace = true`. Its build output lands in the workspace `target/` (`../../target` from here); the justfile's `target_dir` points there.

Nothing is copied into the Xcode project. It links the static library where cargo builds it (`project.yml`: `FFI_TARGET_DIR`, the workspace's `target/`; macOS takes the configuration's profile, `debug` or `release`, so a Debug build can't link a release library left from another build; iOS takes `aarch64-apple-ios{,-sim}/release` by SDK) and compiles the committed Swift bindings in `neverlight-mail-ffi/generated/`. Under `CARGO_TARGET_DIR` (absolute; the Tart image), the justfile passes it to every `xcodebuild` as `FFI_TARGET_DIR`. Building in Xcode after `cargo build` (in `neverlight-mail-ffi`, with or without `--release`) and `just mac xcodegen` picks up the new library.

## Building

### macOS

```bash
just build        # cargo build (release) → xcodegen
just build-debug  # same but debug
just dev          # debug build → xcodegen → launch app
just icon         # generate app icon asset catalog
just xcode-build  # headless xcodebuild (release)
just all          # full pipeline
just lint         # swift-format check of the app's, the helper's, the notification extension's and the tests' Swift; any finding fails (in the root `just all`)
just fmt          # reformat them in place
just clean-cache  # delete SQLite mail cache
```

Swift formatting and lint rules: `swift-format` from the pinned Xcode, configured
by `NeverlightMail/.swift-format` (4-space indent, 120 columns, `#if` contents not
indented, `UseEarlyExits` on). Generated bindings aren't checked.

### iOS

```bash
just build-ios      # cross-compile aarch64-apple-ios → xcodegen
just build-ios-sim  # cross-compile aarch64-apple-ios-sim → xcodegen
just xcode-test-ios-sim  # the Swift tests on the first iPhone simulator (in the root `just all`)
```

`NeverlightMailTests-iOS` runs the same sources as `NeverlightMailTests`, hosted by
the iOS app, whose module is also named `NeverlightMail` (`PRODUCT_MODULE_NAME`)
so the tests import one name. Platform code in a test goes under `#if os()`
(the leak test's `TestWindow`). The recipe needs the iOS platform installed
(`xcodebuild -downloadPlatform iOS`); CI's runners have it.

Then open Xcode, select `NeverlightMail-iOS` scheme, build for device/simulator.

## Core API Surface (what the FFI calls)

```rust
// Session
session::JmapSession::connect(&config) -> Result<(JmapSession, JmapClient)>

// Folders
mailbox::fetch_all(&client) -> Result<Vec<Folder>>
mailbox::find_by_role(&folders, "trash") -> Option<String>

// Thread list + conversations (FFI: sync_email_changes, threads_first_page,
// threads_page_after, cached_threads, cached_conversation, load_conversation)
sync::sync_email_changes(&client, &cache, &account_id) -> Result<EmailChanges>
threads::threads_page(&client, &cache, &account_id, &mailbox_id, after, limit) -> Result<ThreadPage>
threads::cached_conversation / load_conversation(..., &thread_id, &viewed_mailbox_id)
email::get_body(&client, &email_id) -> Result<(String, String, Vec<AttachmentData>)>

// Row actions (FFI: set_thread_flag, move_thread take mailbox + thread ID; the
// row is reread from the cache, so Swift never sends per-email flags)
threads::set_thread_flag(&client, &cache, &thread, op) -> Result<()>
threads::move_thread(&client, &cache, &thread, &to_mailbox) -> Result<()>

// History sync, opt-in per account (FFI: history_sync_folders returns the
// folders in order, empty unless the account opts in; backfill_batch → Extended | Done)
backfill::backfill_order(&folders) -> Vec<String>
backfill::backfill_batch(&client, &cache, &account_id, &mailbox_id, max_per_mailbox) -> Result<BackfillStep>

// Drafts and sending (#10; FFI bridge/drafts.rs: save_draft(FfiDraft),
// set_draft_attachments, push_draft, push_pending_drafts,
// discard_draft -> FfiDiscarded, resume_draft(email_id) -> FfiResumedDraft,
// load_draft(draft_id) -> FfiResumedDraft for one taken out of the outbox).
// Compose is always a draft; Send queues it in the outbox (below), which
// sends it. ordered_senders() orders the From menu (its first is the default From);
// sender_choices() lists the account's own addresses (replies).
CacheHandle::save_draft / set_draft_attachments / load_draft / list_drafts
// Attachment limits (#99): FfiJmapSession::attachment_refusal(attached, filename,
// size) -> Option<String> (server limits + the local cap); ffi_attachment_refusal_local
// without a session. Swift asks before adding a file (MailState+Compose attachIfAllowed).
drafts::AttachmentLimits::check(attached, filename, size) -> Result<(), AttachmentRefusal>
// Mailbox rights (#103): FfiFolder.rights carries core's MailboxRights bits (FolderInfo.rights,
// opaque); ffi_flag_refusal / ffi_move_refusal answer before an action (MailStore moveRefusal,
// deleteRefusal, flagRefusal). Core's set_thread_flag / move_thread check them too.
rights::check_flag(&folders, mailbox_id, op) / rights::check_move(&folders, from, to) -> Result<(), NotAllowed>
// Folders (#331; FFI bridge/folders.rs): create_folder, rename_folder, delete_folder (mail to
// Trash first); ffi_subfolder_refusal / ffi_rename_refusal / ffi_delete_folder_refusal and
// top_level_folder_refusal decide what the sidebar's menus offer (MailStore+Folders, MailState+Folders).
folders::create / rename / delete(&client, ...) -> Result<_, JmapError::Folder(FolderRefusal)>
// Outbox (#11; FFI bridge/outbox.rs, declared in bridge/declarations/outbox.rs):
// queue_draft, drain_outbox -> FfiDrained (next_attempt_at: when to drain again),
// outbox() -> FfiOutboxList (FfiOutboxItem, FfiSendState), retry_outbox, unqueue_outbox -> FfiUnqueued.
drafts::outbox::queue / drain / retry / unqueue / list
drafts::push(&client, &cache, &draft_id, &drafts_mailbox) -> Result<Option<PushOutcome>>   // FFI push_draft -> its notice's text, "" for none (#296); shown as status
drafts::send(&client, &cache, &draft_id, &identities, SendMailboxes) -> Result<String, SendError>
drafts::discard(&client, &cache, &draft_id) -> Result<Discarded>
drafts::import(&client, &cache, &account_id, &email_id) -> Result<DraftId>
submit::get_identities(&client) -> Result<Vec<Identity>>
submit::resolve_sender(&identities, configured, &client.signed_in_as()) -> Option<(&Identity, String)>   // default From
submit::sender_choices(&configured, &identities, &client.signed_in_as()) -> Vec<String>                 // own addresses (replies)
submit::ordered_senders(&cache.sent_from(..), &configured, &identities, &signed_in_as) -> Vec<String>  // From menu, last sent from first; [0] is a new message's From (#152). FFI ordered_senders(), read on connect and after a drain that sent

// Auto-reply (#178; FFI bridge/vacation.rs, declared in bridge/declarations/vacation.rs):
// vacation() -> FfiVacation (opaque: vacation_form() -> Option<FfiVacationForm>, None where
// the server offers none; vacation_summary(); vacation_edited(form) -> FfiVacation, Failed
// naming a bad day), save_vacation(FfiVacation) -> FfiVacation (what was saved).
vacation::get / vacation::set, VacationForm (local YYYY-MM-DD days), VacationResponse::summary()

// Masked Email (#177; FFI bridge/masked_email.rs, declared in bridge/declarations/masked_email.rs):
// masked_email_access() -> FfiMaskedAccess (decided at connect: core access(&auth, &client)),
// cached_masked_emails / masked_emails -> FfiMaskedList (FfiMaskedEmail, FfiMaskedState),
// set_masked_state(id, state), create_masked_email(site, note) -> FfiMaskedEmail,
// edit_masked_email(id, site, note) -> FfiMaskedPurpose (#250; FfiMaskedEmail.typed_site is what
// an edit starts from). The FFI keeps
// the cache (replaced on each read, changed with each change). ffi_recipients(to, cc): core's
// parse, so Swift's match against the list is a case-insensitive compare.
masked_email::access / list / set_state / create (NewMaskedEmail::for_site) / edit (Purpose::typed) / recipients

// Contacts (#179; FFI bridge/contacts.rs, declared in bridge/declarations/contacts.rs):
// sync_contacts() -> FfiContactsSync, contacts_offered(), suggest_contacts(typed) and
// contacts() -> FfiContactList (FfiContact: name, email); ffi_contact_typing / _complete /
// _recipient / _matches are core's rules, so Swift parses no recipient field itself.
contacts::sync / typing / complete / matches / offered, Contact::recipient
cache.suggest_contacts(account_id, typed, 6) / cache.contacts(account_id)

// Push (JMAP EventSource SSE)
push::watch(&client, &EventSourceConfig, on_change) -> PushStop   // listens again by itself; Reconnect or Poll
// FFI bridge/push.rs (declared in bridge/declarations/push.rs): ffi_push_waiter() -> FfiPushWaiter;
// watch(session), wait() -> FfiPushChange (FfiPushKind: Changed, Reconnect, Poll, Nothing), seen(account_id, count)

// Config
config::resolve_all_accounts() -> Result<Vec<AccountConfig>, ConfigNeedsInput>

// Account settings (FFI: ffi_account_settings, ffi_save_account_settings,
// ffi_remove_account). Read from the config file, not resolved accounts, so an
// account that can't connect still shows. Save goes through SetupModel's Edit
// flow (validation, empty token keeps the stored one); remove clears the config
// entry, the stored credential and the cache, then Swift drops the account
// (`removeStored`, `forgetAccount`) and reconnects. Once the entry is gone it
// answers FfiRemoval, CleanupPending if the cached mail is still there: the
// next connect tries again (ffi_finish_removals). An error: still configured.
setup::SetupModel::for_edit(account_id, SetupFields { .., history_sync, signs_in })   // signs_in from FfiAuthKind: a browser account edits only its label and addresses (#154); Swift disables URL and username
config::remove_account(&account_id) -> Result<FileAccountConfig, String>
config::clean_removed(&cache, &account_id)
```

All IDs are strings (JMAP spec). `FlagOp` variants: `SetSeen(bool)`, `SetFlagged(bool)`.
Cache calls use the same string IDs: `save_messages(account_id, msgs)` (membership from each message's `mailbox_ids`), `save_body(account_id, email_id, ...)`.

## Key Design Decisions

- **FFI types ≠ core types** — conversion at the boundary, Swift views never see RustString
- **One cache per process, shared** — `shared_cache()` (`bridge/connect.rs`) opens it on first use; every `FfiJmapSession` and cache call holds a clone, as COSMIC and the TUI share theirs (#197: a handle per account opened the file several times at once). Sessions cache on every fetch; search queries the cache
- **Flag names as strings across FFI** — avoids bridging FlagOp enum hierarchy
- **`@Observable` (macOS 14+ / iOS 17+)** — single `MailState` class, no Combine
- **`Transferable` for drag-and-drop** — `MessageInfo` is `Codable` with custom UTType
- **Multi-account sessions** — `sessions: [String: FfiJmapSession]`, keyed by account ID
- **Offline-first** — cache loaded first for instant display, JMAP fetch overlays
- **Thread rows** — the list's `MessageInfo` rows are threads: email fields are the newest email in the mailbox, `id` is keyed by thread, and `messageCount` / `unreadCount` / `participants` carry the thread. Pages of `ffi_thread_page_size()`; the last row loads more. Selecting a row opens its conversation (cache first, then server)
- **Failures follow core's policy (#17)** — `MailState.handleFailure` asks `ffi_respond(error.recovery, doing)` (`FfiError.recovery`, `BridgeSendable.swift`) and reconnects (delay from `ffi_reconnect_delay`), prompts for a rejected credential and stops retrying, refreshes, retries a sync that failed with `RetryLater` (`scheduleSyncRetry`: core's `FfiSyncRetry` per account gives the wait and a ticket; a routine refresh then, unless a sync worked since, #146), or only shows it. The reconnect loop gets the connect error, so a rejected token never loops. `FfiError.NeedsCredentials` is a rejected credential outside connect
- **Transient status** — action messages ("Message sent", "Moved to X") auto-revert after 3s
- **macOS: Single window** — `Window` scene, Cmd+N replaced to open compose
- **Menu commands (#12)** — `MailCommands` (ContentView.swift): next/previous (⌥⌘↓/↑), and triage on the selection: delete ⌘⌫, archive ⌘E (the folder with role `archive` in the message's account), read ⌘U, star ⇧⌘S. View > Show Original ⌥⌘U (#35). Triage is disabled with no selection or while compose is open (`canTriage`). A bare Delete deletes only with the list focused (`onDeleteCommand`), never in a text field
- **iOS: WindowGroup** — standard iOS app lifecycle
- **Development signing** — Team ID `38HTR6NG9Q`, auto-provisioned certificate
- **No bundled config** — first launch shows setup form, config written to Application Support
- **Settings** — macOS `Settings` scene (Cmd+,) and an iOS sheet (sidebar gear) share `AccountSettingsView`; `MailState` is owned by the App so both scenes see it. Adding an account opens the existing setup sheet (on iOS after the settings sheet closes)
- **Setup flow via core (#128)** — adding an account takes two steps (`SetupView`, `MailState+Setup`): sign in with a token (`ffi_setup_verify`) or the browser (`ffi_setup_verify_oauth` with the grant), which runs core's `setup::verify` (connect, who the server says it is, its addresses, refuse a duplicate) and returns an opaque `FfiVerifiedAccount` holding the credential; then confirm the label and From addresses it suggested and `ffi_setup_save`. Nothing is stored until the save; a wrong URL or token stays on sign-in (`SetupStep`)
- **Drafts (#10)** — compose saves on the device 1.5 s after an edit to To, Subject, Body or the From menu (prefilled reply/forward text isn't an edit) and pushes to Drafts at most every 30 s. Closing compose any way (Close, Escape, iOS swipe) goes through the sheet's `onDismiss` → `composeDismissed()`, which saves and pushes; Send and Discard clear `composeDraftId` first so nothing is kept. In the Drafts folder, Edit Draft (preview toolbar, context menu) resumes a message. Each account pushes its pending drafts after connecting
- **Outbox (#11)** — Send saves the draft and queues it (`queue_draft`), then drains. Each account drains after connecting, at the end of every refresh, and at the drain's `next_attempt_at` (`outboxDrainTasks`). While an account's outbox has anything, an Outbox row sits under its folders (`OutboxSidebarRow`); it isn't a `FolderInfo`, so opening it sets `outboxAccount` and clears `selectedFolder`, and the list column shows `OutboxListView` (Retry, Edit, Discard). Edit and Discard unqueue first; a message being sent can't be changed. On iPhone, `compactColumn` brings the list forward. Saving and queueing need the account's session, so an account that never connected can't queue
- **Auto-reply (#178)** — each account's is read after connecting and at the end of every refresh (`checkAllAutoReplies`, `autoReplyByAccount`: `AutoReplyStatus`). Where the server offers one, the account's sidebar header has a reply button; while it's on, a row under the account shows core's summary. Both open `AutoReplyView` (a sheet on `autoReplySheet`), read afresh. `MailStore.vacations` keeps the `FfiVacation` last read or saved, which a save starts from, so a day left as it was keeps its time. The sheet's dates are `Date`s; `MailStore` turns them into the local `YYYY-MM-DD` days core's form takes
- **Masked Email (#177)** — each account's list is read after connecting and at the end of every refresh, the cache's first (`checkAllMaskedEmails`, `maskedByAccount`: `MaskedEmailStatus`: `notOffered`, `signInAgain`, `known`). Where it's offered, or a new sign-in may get it, the account's sidebar header has a masks button opening `MaskedEmailView` (a sheet on `maskedEmailSheet`): New Address (made, listed, highlighted, copied), and per address Copy, Edit (#250: the row becomes its site and note, `MaskedEmailSheet.editing`, saved by `saveMaskedEdit`), Disable/Enable, Delete (a confirmation). A read sent before a change is dropped (#256): `maskedReads` holds core's `ReadGuard` per account (`FfiReadGuard`); `applyMaskedRead` applies a read only if current, and every change goes through `maskedChanged`. The FFI guards the cache the same way (`bridge/masked_email.rs`, `MaskedCache`: one lock orders each read's save and each change). A message sent to one gets a "Masked" header row with Manage… (`maskedAddress(for:)`). `signInAgain` offers the browser sign-in Settings uses (`reauthorizeFromSettings`)
- **Search (#222; FFI bridge/search.rs, declared in bridge/declarations/search.rs)** — `search_cache(query, order)` runs the cache's search (and `suggest` when it finds nothing) into an opaque `FfiSearch`: core's `search::Results` behind a lock, shared by its `handle()`s. `search_server(handle)` asks that session's server for its next page (core `email::search_account`) and merges it in; a server's failure is the search's (`failure_*`, core `policy::respond`), not an error. Swift (`MailState+Search`, `MailStore+Search`) searches the cache as the field changes, asks the servers on Return (`accounts_to_ask`: one, or every one under `in:all`; a task each, the rows read again as each answers), loads more from `more_accounts` at the last row, and reads rows through `searchProjection` (snippets as `AttributedString`, matches bold). The order is the field's scope bar (`SearchOrder`); "did you mean" is a search suggestion and the empty view's button. `isSearching` holds until the search is cleared or a folder chosen; a change to a listed message runs it again (`rerunSearch`)
- **Contacts (#179)** — each account's address books sync after connecting and at the end of every refresh, one sync per account at a time (`syncAllContacts`, `contactsSyncing`; `contactsOffered` holds the accounts whose session offers them). Typing in compose's To or Cc looks up the entry being typed (`suggestRecipients`; `ComposeSuggestions.asked` drops an answer to an older lookup) and lists matches under the field (`RecipientSuggestions`); a click or Return fills one in (`chooseRecipient`), moving focus hides them. Where offered, the account's sidebar header has a person button opening `ContactsView` (a sheet on `contactsSheet`): names and addresses, searched by core's `matches`, Write opens compose from that account
- **Original HTML (#35, #119)** — each loaded message in a conversation has Show Original (`showOriginal`; on macOS also View > Show Original, ⌥⌘U, on the selected row's newest email), which opens `OriginalMessageView` (a sheet on `originalSheet`; each opening is its own `OriginalSheet.opening`, the sheet's `id`, and a fetch lands only in the opening that asked for it, #242: `openOriginal`, tested in `OriginalSheetTests`): `MailStore.fetchOriginal` → FFI `fetch_original` → core `email::get_original` (the HTML prepared by html-safe-md's `prepare_original`, its `cid:` parts; never cached), shown in the locked-down `WKWebView`. A banner says remote content is blocked, with Load Remote Content (`loadRemoteContent`: `RemoteContent.allowed`, a new view via `.id`), or that it's loaded and what that tells the sender. Nothing is remembered: closing the sheet ends both choices. Followed links go to `openURL`. `OriginalHTML.configuration(remote:html:parts:rules:)` is the view: the message served by `OriginalSchemeHandler` at `nl-msg://message/` with a CSP response header, its parts as `cid:` (WebKit doesn't claim the scheme), a content rule list blocking every network scheme (`compileRules(in:)`, compiled once into Caches, `originalRuleList`), a dead proxy with no failover, JavaScript off, a non-persistent store; `OriginalNavigation` refuses every navigation but the message. Allowed drops the rule list and the proxy and widens the CSP, with `upgrade-insecure-requests`: plain `http:` is asked for as `https:` (#202), so nothing travels in the clear and ATS sees only HTTPS; a host with no HTTPS stays broken. The leak test's allowed control sees only TLS handshakes from loopback, and `OriginalHTMLCorpus.noImages` (scripts, frames, objects) reaches nothing. `OriginalHTMLLeakTests` proves blocked makes no request: a hostile corpus (`OriginalHTMLCorpus`) at `https://` hostnames, with the proxy pointed at a watcher (`LoadWatcher`), and at loopback addresses, which skip any proxy and ATS
- **Trusted senders (#215)** — each account's list is core's string (FFI `ffi_trust_set` / `ffi_trust_level` / `ffi_trust_addresses`, `bridge/trust.rs`, declared in `bridge/declarations/trust.rs`) kept in UserDefaults per account (`TrustPreferences`, `trust.<accountId>`; `MailState.trustLists` mirrors it, `trustPreferences` is replaceable so tests use their own suite), this device's own. `TrustMenu` (a loaded card's footer, the original sheet's header) and Settings' `TrustedSendersSection` set an address to `SenderTrust` none, original or with remote content; a removed account's list goes with it. A loaded card (`ConversationCardBody`, `TrustedOriginalViews.swift`) asks `requestInlineOriginal`: for a trusted sender, `MailStore.fetchTrustedOriginal` fetches the original and core's `FfiOriginal.trust_decision` decides (a DMARC pass for the From's domain from the account's own mail server, on a provider core knows; `docs/trusted-senders.md`); `inlineOriginals` per account/email holds loading, shown (the original inline, `InlineOriginalView`: the locked-down configuration in a `MeasuringWebView` that measures its body's height with our own script after loading and on every width change, so the conversation scrolls, not the page), asked (core's reason in orange over the text), failed or as text (Show as Text, for this opening). Pruned when the conversation changes; a trust change decides the open cards again
- **HTML view helper (#36)** — `nl-html-view`, a command-line tool target (`HTMLViewHelper/`, plus the app's `OriginalHTML.swift` and `OriginalHTMLHandlers.swift`, so it is the same locked-down view) that shows a message's original HTML for clients that don't link WebKit: the TUI, over `crates/html-view/PROTOCOL.md`. The app embeds it at `Contents/Helpers/nl-html-view` (`SKIP_INSTALL`, so an archive stays an app archive), where `crates/html-view`'s `locate()` finds it. It says hello with `window` and `snapshot` (none without a GUI session: `CGSessionCopyCurrentDictionary`), reads requests on a thread and runs them in order on the main actor (`HelperSession`). Snapshot mode (`Snapshot.render`) lays the page out in an unshown window, one pixel tall so the measured height is the content's, makes lazy images eager (a one-pixel view never has them in sight), sizes it to that height (at most 32 000 CSS px), waits until every image has loaded or failed (5 s at most; a blocked one fails at once; and the load itself at most `loadWait`, 10 s: then it's stopped and drawn as it is, so a host that never answers can't hold it), measures again until the height settles, and renders it at the requested scale to a PNG. `nl-html-view snapshot --width N [--scale S] [--allow-remote] < message.html > page.png` does the same without a client. `HTMLViewHelperTests` runs the embedded helper over its pipes: the hello, whole-page snapshots, `cid:` parts drawn, a lazy image far down drawn, a hostile message at a loopback watcher blocked (and the allowed control: TLS only), `noImages` allowed reaching nothing, a host that never answers, resize and remote, a bad request, the command line
- **The terminal client in the release's app** — `just mac tui-dist` builds `neverlight-mail-tui` (release, remapped paths, its own cargo run); the app target's "Embed the terminal client" script runs only when archiving (`runOnlyWhenInstalling`, so only `dist-macos`), copies it into `Contents/Helpers` and signs it (`com.neverlight.mail.tui`, the archive's identity, hardened runtime, timestamp) before Xcode seals the app, and fails if it isn't built. Other builds leave it out. `verify-artifacts` checks it in the DMG (signature, no build paths, it runs); the DMG has its own SBOM (`<dmg>.neverlight-mail-tui.cdx.json`). People link it onto their PATH (apps/tui/README.md)
- **Push through the APNs relay (#311)** — opt-in in Settings (`PushSettingsView`: a Notifications tab on macOS, a row in the iOS settings list), off by default (`PushPreferences.choice`, UserDefaults). On: `registerForRemoteNotifications`; the token reaches `pushTokenArrived` through `PushAppDelegate` (`PushRouter`); the relay endpoint for it (`PushRelay`, `https://apn.neverlight.com`, kept per token in `PushPreferences`), then core's `push_subscribe` per account with that account's own Web Push keys (`PushRoute` in `PushRoutes.swift`, all in one keychain item, AfterFirstUnlockThisDeviceOnly; made and stored before the server is given them, `pushKeysForSubscribing`; new ones with a new credential). The key that opens a notice says whose it is (`PushKeyring.open`): an account id in a notice is unique only on its server, and a notice can name accounts shared with the sender's. The install's own item (`PushKeychain.load`) has the `deviceClientId` and the key every account shared up to v0.9.2: a notice opened with that one is nobody's (plain banner, no server asked, no history written), and an account with a new key has its old subscription replaced (`PushPreferences.supersede`). A server's verification code comes back as a push: `willPresent` hands every relay push to `remotePushArrived`, which decrypts `nl.c` (`WebPush`, RFC 8291) and sends the code back (`push_verify`); a code goes only to the account whose key opened it (`PushCode`: account and subscription id, since two servers can use the same id; one opened with the shared key is dropped), and one that beats its id is kept (`pushEarlyCodes`). No duplicate banners: an account with a verified subscription (`PushPreferences.pushedAccounts`) is announced by its push alone, running or not. `willPresent` shows a new-mail push and hides only a verification (`PushRouter.isVerification`), and the app's own notifiers leave those accounts out (`MailStore.unreadDelta(skipping:)`, shared by the refresh's `checkAndNotifyNewMail` and the iOS background task); the badge still counts them. Runs again after every connect (`startPushIfChosen`): new accounts, a new token, the subscription's renewal. Each pass reaches connected accounts only; `PushPreferences.record` keeps an account that held a subscription and wasn't subscribed this time (not connected, or failed) in `leftover`, so it stays in `holding`. Every step runs in one lane (`inPushLane`), so off waits for a subscribe under way. Off: `push_unsubscribe` on every connected account and every account holding one (`PushPreferences.holding`), then the keys are deleted; one not connected or not reached keeps them, and is told after the next connect. Taking push away (`MailState+PushRemoval.swift`) has two steps, each persisted until done: the subscription is destroyed at its server (`holding`; needs a session), then its key and shared credential are deleted (`PushPreferences.cleanup`, `finishPushCleanup`; needs none, and runs again at each subscribe, publish and start). An account in `cleanup` is given no key and isn't subscribed (`pushPaused`), so an old key is never reused. Turning push off sets `wiping` until everything is deleted (`PushRouteStore.wipe`). A keychain that can't be read, or refuses to delete, is a failure and never taken for an empty one. Removing an account does both steps first and fails visibly if either can't be done (`retirePush`). Replacing its credential (`submitOAuthReauth` once the new sign-in worked, a settings save that `credentialChange` calls `.replaced`: a new token, server or username; a token typed at the prompt, `replaceToken`) destroys it first too (#366, `releasePushSubscription(beforeReplacing:)`): a subscription is the credential's (RFC 8620 §7.2), out of the new one's reach. That never stops the sign-in; a failure shows `oldSubscriptionLeft` (revoke the old sign-in at the provider). The account is marked for a new key at once (`PushPreferences.rotate`), so quitting before the next step loses nothing. Its bookkeeping is forgotten only once the new credential is stored (`newCredentialStored`), so a save that fails still knows the old one's subscription; one removed before a save that then fails is made again by the next connect's subscribe. `submitOAuthReauth` fixes the account and URL before its first wait. Reset (`resetPush`, a confirmed button in the pane): unsubscribe everywhere reachable, delete every keychain item and `PushPreferences`, and if on, subscribe again with new keys; it keeps the install id (`PushKeys.generate(installId:)`) and lists unreached accounts in `PushPreferences.leftover` (part of `holding`), so the next subscribe there (core replaces every subscription with that deviceClientId) or the next turn-off reaches them. The notification service extension (`NotificationService/`, targets `NotificationService` and `NotificationService-iOS`, `com.neverlight.mail.notifications`; only `PushCrypto.swift`, `PushNotice.swift`, `PushRoutes.swift` and `InboxCheck.swift`, no FFI) decrypts each push with the keys from the shared keychain group and writes the banner (`PushBanner`: the name of the account whose key opened it, "New mail"); a new-mail banner carries its delivery (`PushRepeat`: whose it is, and each server account with its `EmailDelivery` state, `userInfo["nl.delivery"]`) and replaces a banner already shown for the same one (`getDeliveredNotifications`, waited on at most 2 s; no filtering entitlement, so the earlier banner is removed instead), #366; every push is logged first (#366: `PushReading`, its `logText`: read with each account's `EmailDelivery` state, or why not; category `push`, beside the app's own `app banner` lines from `notify`); the app keeps the names with the keys (`publishPushRoutes`); a write that fails deletes the keys and the shared credentials (`PushRouteStore.publish`), so nothing stale names or asks for an account. A verification code it gets is stashed in the keychain (`PushKeychain.codes`), and the app sends it back after its next subscribe. On macOS the extension is sandboxed (keychain only). Releases name each target's profile: `NL_APP_PROFILE` and `NL_EXT_PROFILE` ("Neverlight Mail Notifications App Store" / "… Developer ID"; secrets `IOS_EXT_PROVISION_PROFILE`, `MACOS_EXT_PROVISION_PROFILE`). Entitlement `aps-environment` from `APS_ENVIRONMENT` (Debug development, Release production; `PushRelay.environment` matches). The pane's "On your mail servers" (`ServerSubscriptionsSection`, #366) lists each account's subscriptions as its server has them (FFI `push_subscriptions` → `FfiSubscriptionList`, core `push_subscription::listed`; `ServerSubscription.whose` by this install's `deviceClientId`), read when it opens; another install's can be removed (`push_destroy`, in the push lane, confirmed). Each account's check for the extension (#365, `PushCheck` in `PushCrypto.swift`: API URL, server account id, Inbox id, `Authorization` and `validUntil`, from FFI `push_access` → core `JmapClient::access`) is kept in the shared keychain (`PushKeychain.inboxChecks`, AfterFirstUnlockThisDeviceOnly) by `shareInboxChecks`: after naming accounts and at the end of every refresh (`requestShareInboxChecks`, in the push lane), only while push is on, rewritten only when changed; an account not reached keeps its last while it holds a subscription (`PushCheck.merged`); deleted first when push is turned off, whatever the unsubscribe manages, and whenever push is off. The extension checks each new-mail push with the account's server first (#365, `InboxCheck.swift`, also built into the extension: `Email/query` unread in the Inbox since its last check, less `slack`, plus `Email/get` of `receivedAt`, one request through an ephemeral `URLSession` that follows no redirect, https only, 12 s at most): new mail not yet announced → `interruptionLevel` `.active`, else `.passive`, a check that couldn't be made too (decided on the issue); what it found is its own keychain item (`PushKeychain.inboxSeen`: the last `receivedAt` and the last 50 ids announced), kept only from a check that worked. A repeat (#369) keeps the loudness of the banner it replaces. A check that couldn't be made is passive unless the user chose Sound anyway (`InboxCheck.WhenUnchecked`, `PushPreferences.whenUnchecked`, kept through a reset; the pane's picker while push is on, `requestWhenUnchecked`); `shareInboxChecks` copies it to the keychain (`PushKeychain.whenUnchecked`, deleted with the push keys), where the extension reads it. Becoming active, the app removes a push's passive banners (`clearQuietBanners`, first thing in `handleScenePhase(.active)`; `PushRepeat.quiet`: passive and carrying a delivery), never one that sounded, its own, or the badge. `InboxCheck.run` takes the fetch, so `InboxCheckTests` cover it without a server. User docs: `docs/push-notifications.md`
- **First run (#323)** — after a connect that reached an account (`FirstRunFlow.shouldShow`: `sessionCount() > 0`, not just a finished connect), once per install (`FirstRunPreferences`, a version number in UserDefaults: raise `current` to show a new step to everyone), `FirstRunView` (a sheet from the App's window, on `showingFirstRun`): Notifications (`NotificationLevel`: none, while the app runs, also when it's closed) and, on macOS with a working updater, Updates; then done. A new install sees it after the setup sheet; an existing one after updating. Each step starts at what's set and applies only on Continue, which waits until it's applied (buttons disabled meanwhile), through the panes' own calls (`applyNotificationLevel`: `setBannerChoice`, `turnPushOn`/`turnPushOff`; `AppUpdates.setChecks`). Notification choices, the flow's and Settings' banner switch, run one at a time in the order made (`NotificationChoiceLane`): turning one on waits on the system's prompt, and a choice made meanwhile must not be undone by the earlier one finishing after it; its text is the panes' (`PushExplainer`, `UpdateExplainer`). Not Now or closing it marks it seen. Banners are their own opt-in (`BannerChoice`, `BannerPreferences`, Settings → Notifications' first switch): the system is asked for permission only when they're chosen (`asksPermissionAtLaunch`), never cold at launch, and `checkAndNotifyNewMail` and the iOS background refresh show none unless chosen. An install that never chose is settled once (`settledBannerChoice`: already allowed → on, else off), so an update keeps banners a user had
- **Several conversations (#333, macOS)** — the list selects a set (`selectedIds`, changed through `select`). One row is the open conversation (`selectedMessage`); several open and mark read nothing, and the preview counts them. Actions and drags take `selectedRows`, or only the row under the menu or drag if it isn't selected (`actionRows`). `runBatch` (`MailState+Batch`) changes them one after another on the usual lane, shows the list once at the end, goes on past a refused one, stops an account whose connection or sign-in is lost, and says how many didn't change and why. A drag carries `MessageDrag`. iOS selects one
- **Mail links (#330)** — `mailto` is a URL type in both Info.plists (project.yml); `onOpenURL` on the window's view and a followed link in a message (`MarkdownBody`'s `onMail`, `OriginalMessageView`, which closes its sheet first; `MessageLinks.isMail`) go to `openMailto`: core's `ffi_parse_mailto` (`FfiMailto`: `Compose` or `Refused` with why, shown). The link waits in `pendingMailto` for the accounts (the end of `connect`, setup) and for every sheet to close, compose above all (a draft is never replaced); `deliverPendingMailto` runs on each of those, from the sheets' `onDismiss` and after `composeDismissed` has taken the draft. Compose opens on the usual account and From; prefilled text isn't an edit, so no draft until one. Bcc fills compose's Bcc (#350), always named in the status; other fields are left out and the status says so (core `notice`). On macOS, Settings → Reading shows which app opens `mailto:` and offers to make this one the default (`DefaultMailApp.swift`: `MailLinkHandler`, NSWorkspace `setDefaultApplication`, which the system confirms with the user; a failure is shown there). iOS has no such call: becoming the default there needs Apple's `com.apple.developer.mail-client` entitlement (requested by the account holder), then the user picks it in Settings
- **Sorting rules (#339; FFI bridge/rules.rs, declared in bridge/declarations/rules.rs)** — one set for every app and account, kept in a message in whichever account holds it (core `rules`). `checkSortingRules` (`MailState+Rules`, `MailStore+Rules`) runs after connecting, before any sync, and at the end of every refresh: it finds the home (`holds_rules` per session; the known home asked first), loads it (`load_rules` → opaque `FfiRules`: `rules_state` and the rules read one field at a time as flat structs) and gives it to every session (`use_rules`; `clear_rules` when none or several). Each session's `sync_email_changes` then sorts the Inbox mail it found created (core `sort_new`); what failed waits in the session (`take_sort_report`) and is shown in the status. Settings → Rules (`SortingRulesView`; a macOS tab, an iOS row) edits a copy of the rules (`SortingRule`, `SortingRules.swift`); core's builder (`FfiRuleSetBuilder`) checks it (`builder_problems`, each naming its rule) and `save_rules(base, edited)` writes it over what was loaded. Another app's save first fails it (shown), and what's there is loaded; an edit under way is kept. With no rules the first save picks the account; several homes, an unreadable set and a newer format are shown, and none run (a save replaces only an unreadable one). The rules' folder is hidden (`ffi_is_rules_folder`, in `convertFolders`). Boundary: `FfiRulesBoundaryTests`
- **Mark as read (#325)** — an opened row with unread mail is marked read after the chosen wait if still selected (`scheduleAutoRead`, `MailState.markReadWait`). A flag change to the open row leaves the conversation, its scroll position and the wait alone (#379): the list hands every change of the selected row to `selectedRowChanged`, and `ConversationUpdate` decides (another thread opens, a reply reloads without emptying, a load that never finished is finished); marked read any way, the wait ends. The choice is this device's own: `MarkReadPreferences` (UserDefaults, core's key; unknown → core's default, 5 s), Settings → Reading (`ReadingSettingsView`: a macOS tab, an iOS row). The choices, labels and delays are core's `MarkRead` over the FFI (`FfiMarkRead`, `ffi_mark_read_*`)
- **Updates (Sparkle, macOS only)** — `Updates.swift`: `AppUpdates` holds `SPUStandardUpdaterController` (nil in Debug: a 0.0.0 build would see every release as newer), "Check for Updates…" after About (`UpdateCommands`), and Settings → Updates (`UpdateSettingsView`): automatic checks off until turned on (`UpdateChecks`; Info.plist `SUEnableAutomaticChecks` false, so Sparkle never asks), what a check sends. Feed `SUFeedURL` = `releases/latest/download/appcast.xml`; `SUPublicEDKey` from `SPARKLE_PUBLIC_KEY` (project.yml); `SURequireSignedFeed` and `SUVerifyUpdateBeforeExtraction`; no system profiling. The package is pinned by commit in project.yml (`packages:`; Package.resolved isn't kept). `just mac dist-macos` keeps packages in its work dir (`-clonedSourcePackagesDirPath`) to reach Sparkle's `sign_update`, signs the DMG with `SPARKLE_ED_KEY` (stdin, never a file; 1Password `sparkle-ed-key`, the `release` environment) and writes and signs `appcast.xml` (this release only: `sparkle:version` is the build number, arm64, macOS 14); the release attaches it, and `verify-artifacts` checks it offers this DMG and that the feed's and the DMG's signatures verify with the app's own `SUPublicEDKey` (`dist/verify-update-signatures.swift`, CryptoKit, the public key only; Sparkle's `sign_update --verify` needs the private key)
- **Typed bridge errors** — every bridge call throws `FfiError` (#14): `NeedsSetup`, `TokenNeeded`, `OAuthReauth`, `ConfirmMailbox` (prompt from the case; the last asks whether the mailbox a sign-in opened is the account's, `MailState+ConfirmMailbox`: yes records it, `ffi_confirm_mailbox` with the question's `confirmation_id`, so it counts only for the mailbox asked about, or saves the new sign-in, `ffi_reauth_confirm`; anything else changes nothing), and `Reconnect` / `RetryLater` / `Resync` / `Failed` / `NeedsCredentials` with a message. Decide from the case, never the text; `FfiError: LocalizedError`, so `errorMessage()` shows it

## State Machine Invariants

- **JMAP TOC is canonical truth** for folder contents. Cached SQLite TOC is only a fast provisional view.
- **TOC reconciliation rule:** when cached and live JMAP TOC differ, apply JMAP results and treat cache as stale.
- **Selection safety rule:** after TOC apply, if `selectedMessage` is missing from canonical TOC, clear `selectedMessage` + `messageBody`.
- **Folder eviction safety rule:** if selected folder cannot be resolved in canonical folder set, clear `selectedFolder`/message viewport immediately and surface error phase.
- **Folder revalidation trigger rule:** selected-folder canonical revalidation runs after any folder snapshot refresh (including mutation/flag aftermath), not only explicit mailbox selection.
- **Action routing rule:** message actions take their account from `message.accountId`, never from the UI's selection (it may be stale) or from a mailbox ID alone (unique only within an account). A move to another account's folder is refused (#332).
- **Delete/move rule:** JMAP moves are atomic (`Email/set` with mailboxIds patch) — no postcondition verification needed.
- **iOS external-change convergence:** run targeted inbox reconcile on scene `.active` (the selected folder and the inbox, before the refresh) and after push change signals (with the refresh: the changed account's inbox, unless it's the selected folder, which the refresh reloads; `FocusedReconcilePlanner.afterPush`).
- **New-mail notifications:** told from the folders' unread counts (`checkAndNotifyNewMail`: a baseline at the refresh's start, the counts after its folder fetch), as soon as that fetch is in, before the selected folder reloads. A push's refresh fetches only the account it named (`refresh(accountId:)`; every account when it restarts a stuck one), and `fetchFoldersWithReconnect` fetches accounts at once.
- **Error surfacing on iOS:** delete/move failures are durable alerts with retry, not transient status-only messages.
- **Intent lane rule:** SwiftUI dispatches mailbox/lifecycle/setup/compose actions via `request*` entrypoints on `MailState`; view code should not spawn ad-hoc async tasks for these operations.
- **Push (#17, #253, #254):** each session runs core's `push::watch` in a task from connect (`bridge/push.rs`, `Push`), which keeps a state, not a queue: a change count, the types changed and whether the watch stopped, since Swift last handled it. `MailStore.waitForChanges` makes one `FfiPushWaiter` over every session and waits once in Rust (a bridge call can't be cancelled, so a wait per account held one account's change up to five minutes behind another's, #253); it returns the first account's `PushNews`: changed types, `reconnect` (a refused stream: `handleFailure` with `FfiError.Reconnect`) or `poll` (no push: poll every `ffi_poll_interval_secs` (1 min), a routine refresh; after `ffi_push_reprobe_after_secs` (15 min) the next wait watches again), or nil after five quiet minutes. A wait takes nothing: the idle loop calls `news.handled()` after acting on it, and until then the next wait reports it again, so a watcher stopped mid-wait loses no change (#254). `handled()` goes through the waiter, so it marks the push the news came from, never a reconnected session's. Tested in `bridge/push_tests.rs`; the boundary in `FfiPushBoundaryTests`.
- **Refresh lane (#17):** `MailStore.refreshGate` is core's `RefreshGate` over the FFI (`FfiRefreshGate`, monotonic seconds). `enqueueRefresh` asks it (start, queue, throttle 1.5 s unless forced, or restart a stuck one); `refresh()` ends with its ticket (`completeRefreshCycle`). The watchdog checks at the gate's stuck time (90 s) and asks the gate, never its own threshold.
- **Mailbox lanes:** delete/move intents run on a mutation lane; read/star intents run on a flag lane so flag toggles are not serialized behind move/delete work.
- **Stale-apply guard rule:** stale suppression for folder/message/search and operation-level paths is store-owned via typed tickets, not UI-owned raw generation math.

## Cross-Client Architecture Note

This is the third frontend for `neverlight-mail-core`. The same engine powers:
- **neverlight-mail** — COSMIC desktop client (Rust, libcosmic/iced)
- **neverlight-mail-tui** — Terminal client (Rust, ratatui/crossterm)
- **neverlight-mail-macos** — macOS/iOS client (Swift, via FFI bridge)

All three share the same JMAP engine, config format (the TUI has files of its own, #377), credential resolution, SQLite cache schema, and JMAP client. The only difference is how they call it: the Rust clients use `neverlight_mail_core::*` directly, the Swift client goes through the `neverlight-mail-ffi` bridge crate.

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
- `async fn -> Result<T, FfiError>` → Swift `async throws` (a shared enum error needs `extension FfiError: Error`; ours is `LocalizedError` in `BridgeSendable.swift`)
- `Vec<u8>` return → `RustVec<UInt8>` (use `.as_ptr()` + `.count` for `Data` init)
- `&str` return → `RustStr` (use `.toString()`)
- `Vec<TransparentStruct>` not supported → use opaque list wrappers
- `Vec<String>` does NOT work inside transparent struct fields — use flat args instead
- `Option<u64>` and `Option<String>` work in transparent struct fields
- Multiple opaque types need separate `extern "Rust"` blocks
- **Error rendering:** bridge calls throw `FfiError` (its `errorDescription` is the message); `errorMessage()` also still unwraps a `RustString` error
- Build script: `swift_bridge_build::parse_bridges(vec!["src/bridge.rs"]).write_all_concatenated(out_dir, crate_name)`
- The `async` feature provides a global tokio runtime — no manual setup needed
- **Boundary tests (#33):** `src/bridge/fixtures.rs` exposes `ffi_fixture_*`: each
  list and result type built from fixed core values through the real
  conversions, each `FfiError` case, and echoes of every transparent struct
  and enum shape, `String` and `Vec<u8>`. `FfiBoundaryTests.swift` checks every
  field both ways. They're in every build (the committed bindings must match
  in debug and release); the app never calls them. Add a fixture and a test
  when adding a bridge type. `just all` runs the Swift tests under Address
  Sanitizer (`just xcode-test-asan-debug`), which catches double frees and
  use-after-free at the boundary, and again on the iOS simulator
  (`just xcode-test-ios-sim`).

## What to Avoid

- Putting mail logic in Swift — everything routes through the bridge
- Using `Vec<String>` in transparent struct fields
- Editing generated `.xcodeproj` by hand — use `project.yml` + `xcodegen`
- Calling `RustVec.count()` as a method — it's a property (`.count`)
- Bundling credentials or config.json in the app — use the setup flow
- Using `\(error)` directly on FFI errors — always use `errorMessage(error)`
- Protocol abstraction layers — this is JMAP-only, no IMAP fallback
