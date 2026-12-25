# Claude Context: neverlight-mail-tui

**Last Updated:** 2026-03-08

## What This Is

Terminal email client built on [neverlight-mail-core](../../crates/core) using [ratatui](https://ratatui.rs/) + crossterm. Feature-complete for daily email use — read, write, search, multi-account.

Shares the same JMAP email engine as [neverlight-mail](../cosmic) (COSMIC desktop client). Same config files, same credential resolution, same JMAP client.

**This is a JMAP-only client.** No IMAP, no SMTP, no melib. Sending uses JMAP `EmailSubmission/set`, not SMTP. Push uses JMAP EventSource SSE, not IMAP IDLE.

## Read First

- `docs/code-conventions.md` (repo root) — Code style, state modeling, error handling. **You must follow this.** Shared across the workspace: enums over boolean flags, `let-else` over nested `if let`, no `#[allow(...)]` without discussion, warnings are errors.
- `crates/core/CLAUDE.md` — Engine architecture, JMAP design rationale.

## Structure

```
src/
├── main.rs          — Arguments (`vault create`, a `mailto:` link: core `mailto::parse`, refused before the
│                      terminal is taken), terminal setup/restore, picker init, async event loop (tokio::select!)
├── transfer.rs      — `grant-for <session-url>` (desktop: paste the host's key in raw mode, confirm its fingerprint, browser sign-in for the host, print the sealed grant; stores nothing) and `import-grant` (host: needs the keyring or the vault, shows a one-time key, takes the grant, renews, verifies and saves) (#151, core `setup::transfer`)
├── terminal_id.rs   — Which terminal this is, by XTVERSION (works over ssh, where the environment
│                      doesn't say): WezTerm gets iTerm2 images, Konsole none (neither draws
│                      kitty's unicode placeholders, which ratatui-image's kitty path uses)
├── vault.rs         — A host with no keyring (#151, core `secrets`): the vault's passphrase at start (no echo, crossterm raw mode), `vault create` (a new passphrase: core's `check_passphrase`, 12+ characters, asked again up to three times); one TUI at a time has it open
├── compose.rs       — ComposeState, quote/forward helpers
├── setup.rs         — Account setup on core's `SetupModel`: sign in (Enter: the browser; or a username and token), confirm label and From, save
├── ui.rs            — Three-pane ratatui layout (thread rows, conversation), compose overlay, inline images
└── app/
    ├── mod.rs       — App state, AccountState, AppEvent
    ├── bg_result.rs — BgResult: what a background task sends back (applied in apply/dispatch.rs)
    ├── actions.rs   — Flag/move handlers (toggle read/star, trash, archive); a move takes its
    │                  row out as a `MovedRow` (the list it left, `ShownList`), and a failed
    │                  one puts it back, selected, only if that list is still on screen
    ├── attachments.rs — Received attachments (#40): `v` lists, `s` saves, `o` opens (core `attachment`)
    ├── compose.rs   — Compose key handling
    ├── drafts.rs    — Drafts: autosave, push, Esc keeps / Ctrl-X discards, Ctrl-S queues, `e` edits (#10), Ctrl-A attaches (#38)
    ├── outbox.rs    — Outbox (#11): drains (connect, reconnect, after a queue, at the next attempt); the Outbox row and its keys
    ├── images.rs    — Image picker/protocol detection
    ├── lanes.rs     — Lane epochs, stale apply protection; the refresh gate (core `RefreshGate`, #17):
    │                  push changes and `Resync` request a refresh, one running queues the next,
    │                  a watchdog task restarts one stuck past 90 s
    ├── masked_email/ — Masked Email (#177, core `masked_email`): mod.rs, each account's list
    │                  (`MaskedEmails`: the cache at once, then the server when its folders
    │                  load; a read sent before a change is dropped, `masked_reads`, core
    │                  `ReadGuard`, #256, and cached only when applied); a message to one gets a line under its date (`sent_to_line`);
    │                  `M` opens `MaskedPanel`: the list (`d` disable, `e` enable, `x` `x`
    │                  delete, `n` new, Enter edit (#250): `form.rs`'s two fields, new or
    │                  edited (`FormFor`); `keys.rs`'s `decide` maps keys, tested without
    │                  an App), or, for an OAuth
    │                  account with no stored scope (#176), `SignInOffer`: Enter returns
    │                  `AppEvent::SignInAgain`, `main` runs `setup::sign_in_again` (leaves the
    │                  screen, browser sign-in, core `save_reauth`), sign_in.rs's
    │                  `signed_in_again` swaps the account's auth and connects it again.
    │                  create.rs: `n`'s form (`NewForm`, keys in `form_key`, tested), core
    │                  `NewMaskedEmail::for_site`; the new address is listed and selected
    ├── contacts/    — Contacts (#179, core `contacts`): mod.rs, each account's address books
    │                  synced when its folders load (one sync at a time, `ContactsSyncing`);
    │                  To and Cc suggest while typing (`Suggestions` on `ComposeState`: ↑↓,
    │                  Enter fills in `Name <address>, `, Esc hides; `suggestion_key`).
    │                  book.rs: `C`, `ContactsPanel`: the book filtered by core
    │                  `contacts::matches`, Enter writes to one
    ├── folders.rs   — Folders (#331, core `folders`): `F` opens `FolderPanel` on the selected folder
    │                  (`n` new, `s` subfolder, `r` rename, `x` then `y` delete; `choose` maps the
    │                  menu's keys). Changes run on the account's Mutation lane, after its moves;
    │                  the panel keeps the keys until the server answers. `set_folders` keeps the
    │                  selection on its folder by ID when the list changes
    ├── original/    — The original HTML (#36) through the HTML view helper (crates/html-view):
    │                  `O` the preferred way (core `ViewConfig`, `P` switches), `W` a window,
    │                  `I` inline. place.rs (tested): what this terminal offers (a desktop
    │                  session: Wayland on Linux, a local login on macOS; kitty, iTerm2 or
    │                  sixel, never halfblocks), the snapshot's width and scale, the crop. session.rs: one showing, a task: core
    │                  `email::get_original`, `Helper::start`, `Show`, then the app's requests
    │                  (`Resize`, `Remote`) in and the helper's events out as `BgResult::Original`
    │                  (snapshots decoded there); dropping `OriginalView` closes it. Inline,
    │                  the page is one tall image cropped to the scroll (ui/original.rs), a
    │                  new snapshot when the pane's width changes; links numbered under it with
    │                  their text (html-safe-md `original_links`), since most are tracker redirects
    ├── trusted.rs   — Trusted senders (#215, core `trust`): `t` opens `TrustPanel`, an account's
    │                  list (the open message's sender on top); Enter steps a row's level, and
    │                  only closing applies and saves (`apply_trust_panel`, `ClientPrefs.trusted_senders`),
    │                  so a level stepped past never loads anything. Closing or leaving the
    │                  conversation stops its trusted original (`close_trusted_original`). `show_trusted`, after each conversation shown:
    │                  the newest message inline by itself (`Origin::Trusted`), once per message
    │                  (`tried`); the session runs core `trust::decide` on the fetched original
    │                  before the helper starts (`Update::NotTrusted` says why), and remote
    │                  content only at its level. A trust change closes one shown by itself;
    │                  `O`'s (`Origin::Asked`) are left alone
    ├── mailto.rs    — `mailto:` links (#330): the argument's, and one followed in the original
    │                  (`follow_link`: mail to compose, the web out). It waits in `pending_mailto`
    │                  while compose is open (compose takes every key, so nothing else blocks it);
    │                  `main` runs `deliver_pending_mailto` before each frame. Bcc fills Bcc (#350),
    │                  named on the status line; other fields are left out, said there too
    ├── move_picker.rs — `m` (#334): `MovePicker`, the folders of the selected thread's own account
    │                  that take mail, filtered by path; holds the thread it opened on, so a
    │                  reload can't change what moves; Enter runs `move_selected`, as Archive does
    ├── notify.rs    — New-mail notices (#328, core `NewMailWatch`): `N` steps off / OSC 9 / OSC 777 /
    │                  bell (`ClientPrefs.terminal_notice`) and sends a sample. `set_folders` announces
    │                  the active account's; while on, another account's push or poll reads its
    │                  folders (`check_for_new_mail`, one at a time) into `AccountNews`, never into
    │                  `AccountState::folders` (empty there is what loads an account when it's
    │                  switched to). `main` writes `take_notices` between frames; `Passage` wraps
    │                  for tmux. Moves and flag changes tell the watch, so they aren't new mail
    ├── navigation.rs — Keyboard/mouse handlers, focus cycling, load more at the last row
    ├── search.rs    — Search (#222, core `search`): `SearchState` (typing or browsing); each
    │                  keystroke runs the cache's search (and `suggest` when it finds nothing:
    │                  Tab takes it), Enter asks each server (`SearchQuery::accounts`, core
    │                  `email::search_account` in a JoinSet) into core's `Results`; `o`: `SearchOrder::next`;
    │                  the last row asks for more pages. Background reloads leave a search
    │                  alone (`spawn_load_threads`), but a refresh still delta-syncs and
    │                  drops the page (`spawn_sync_under_search`, #248); moving folder or
    │                  account leaves it.
    │                  ui/search.rs: the typing line, the order in the title, snippets
    ├── rules/       — Sorting rules (#339, core `rules`): mod.rs, `SortingRules`: core `Looks`
    │                  (each connected account looked at with core `load` at start, on each
    │                  refresh and after a reconnect; settled, then published to every sync)
    │                  and the panel. The active account's sync (`spawn_synced_page`) runs with
    │                  its sort (core `sort_created`) in a task the folder lane can't abort (a
    │                  sync reports what it created once), the page after it; another account's
    │                  push, poll or retry syncs and sorts it while there are rules
    │                  (`sort_new_mail`), and all of them at the first settle and each refresh.
    │                  What a rule couldn't do goes to the status line. `set_folders` hides the
    │                  rules' folder (`without_rules_folder`). panel.rs: `S`'s `RulesPanel`, a
    │                  draft edited with core `rules::edit`: the list (`Place::List`) or one
    │                  rule's `rows`; `key` decides, tested without an App. editing.rs: opening
    │                  (each connected account's folders, from the cache or the server), saving
    │                  over the home's version (a first save: the account `a` picked); refused:
    │                  the edit kept, the accounts looked at again, `u` shows theirs
    ├── sync.rs      — Folder, thread-page and conversation loading (core `threads`)
    ├── test_support.rs — (tests) an `App` on an in-memory cache, accounts that never connect
    │                  (a test that needs a client gives one an offline `JmapClient` on core's
    │                  `JmapSession::for_test`, feature `test-util`, this crate's dev-dependency);
    │                  a search's server hits shown, the selection moved away (#236–#238)
    ├── vacation.rs  — The auto-reply (#178, core `vacation`): `A` opens a panel on core's
    │                  `VacationForm` (on/off, first day away, day back, subject, text);
    │                  Ctrl-S saves. Each account's is read when its folders load
    │                  (`AutoReplyState`): `↩ away` in the account list, its summary on the
    │                  status line
    └── watch.rs     — JMAP EventSource push + reconnect scheduling
```

## How It Works

### Startup
`App::with_accounts()` resolves all accounts via `config::resolve_all_accounts()`, connects each via `JmapSession::connect()` (failures are non-fatal), opens the SQLite cache, then spawns folder loading + EventSource push watchers for each account.

### Event Loop
`main.rs` runs a `tokio::select!` loop over three sources: crossterm `EventStream` for key/mouse events, an `mpsc` channel for background task results (JMAP fetches, flag ops, sends, push events), and an image resize channel for `ThreadProtocol` resize requests. UI redraws every iteration.

### Multi-Account Model
`Vec<AccountState>` holds per-account config, `JmapClient`, and folders. `active_account: usize` selects which account is displayed. Keys `1`-`9` switch accounts.

### Data Flow
```
JmapSession::connect → JmapClient
  → mailbox::fetch_all(&client) → cache.save_folders → select folder
  → cache.load_threads (instant) + sync_email_changes → threads_page (authoritative)
  → one row per thread, newest first; load more continues after the last row's cursor
  → open row: threads::cached_conversation (instant) → threads::load_conversation
  → per email: cache.load_body || email::get_body(&client) → cache.save_body → render
```

History sync is opt-in (`history_sync` in the account's config). For an account that opts in, each folder load starts `backfill::sync_history` in a task unless one is running. It pauses while the active account's thread list syncs.

### ID Types
All identifiers are strings. `email_id: String` (JMAP Email ID), `mailbox_id: String` (JMAP Mailbox ID), `thread_id: Option<String>` (JMAP Thread ID), `account_id: String` (local UUID). No u64 hashes anywhere.

### Background Tasks
All JMAP and cache calls run via `tokio::spawn`, sending results through `BgResult` enum on an `mpsc::UnboundedSender`. The main loop applies results to app state.

### BgResult Variants
- `Folders` — folder list loaded
- `Threads` (source `Cached` / `Synced`) / `MoreThreads` — thread-list pages
- `Conversation` — a thread's emails with bodies
- `FlagOp` — thread flag confirmation/rollback (carries the pre-op flags)
- `MoveOp` — thread trash/archive confirmation/rollback (JMAP moves are atomic — no postcondition check)
- `Search` — the cache's hits (with "did you mean"), or one server's page or failure
- `Draft` — draft saves, queues, discards, resumes, pending pushes
- `Outbox` — drains, the outbox list, Retry / Edit / Discard results
- `Vacation` — an auto-reply read (for the account list, or for the panel) or saved
- `MaskedEmail` — an account's masked addresses (cached, or fetched), one's state changed, or one made
- `Contacts` — an account's contacts synced, a lookup for To or Cc, or the book for `C`
- `Folder` — a folder created, renamed or deleted
- `Rules` — a look for the sorting rules, a sort's failures, the panel's accounts, a save
- `Original` — the original's session: shown (its links), a page, a link followed, closed, failed
- `NewMailCheck` — the folders of an account that isn't active, for its notices
- `PushStateChanged` — EventSource state change (the active account refreshes; another is checked for new mail while notices are on)
- `PushStopped` — the push watcher stopped: reconnect, or poll
- `PollTick` — while polling: a routine refresh
- `PushRetry` — polling long enough: watch push again
- `Reconnected` — reconnect attempt result

### Optimistic Updates
Flag toggles and moves update the UI immediately, then sync with JMAP in background. On failure, the UI reverts. Cache tracks pending operations for crash recovery.

### Lane Epochs (Stale Apply Protection)
Async completions carry lane epochs so stale results are dropped instead of mutating current state. Flag changes and moves instead run on per-account lanes (`queue_account_lane`, `AccountLane`): each waits for the account's previous one, none is aborted, and every result applies (#294: an aborted one could stop after the server applied it and before the cache settled it, or land after the next).

### Core API Surface (what the TUI calls)
```rust
// Folders
mailbox::fetch_all(&client) -> Result<Vec<Folder>>
mailbox::find_by_role(&folders, "trash") -> Option<String>

// Messages
sync::sync_email_changes(&client, &cache, &account_id) -> Result<EmailChanges>
threads::threads_page(&client, &cache, &account_id, &mailbox_id, after, limit) -> Result<ThreadPage>
threads::cached_conversation / load_conversation(..., &thread_id, &viewed_mailbox_id) -> Result<Vec<MessageSummary>>
threads::set_thread_flag(&client, &cache, &thread, op) -> Result<()>   // row's emails in the mailbox
threads::move_thread(&client, &cache, &thread, &to_mailbox_id) -> Result<()>
email::get_body(&client, &email_id) -> Result<(String, String, Vec<AttachmentData>)>

// Drafts and sending (#10): compose is always a draft
drafts::push / discard / resume / push_pending (after folders load)
drafts::outbox::queue / drain / retry / unqueue / list   // Ctrl-S queues; drains send (#11)
submit::get_identities(&client) -> Result<Vec<Identity>>

// Auto-reply (#178): None when the account's server doesn't offer one
vacation::get(&client) -> Result<Option<VacationResponse>, JmapError>
vacation::set(&client, &VacationResponse) -> Result<(), VacationError>
VacationForm::new(&v) / form.response(&was) -> Result<VacationResponse, BadDay>   // local YYYY-MM-DD days
VacationResponse::summary() -> Option<String>   // while on: "replying until 2027-01-03"

// Masked Email (#177): nothing sent where not offered
masked_email::access(&auth, &client) -> MaskedEmailAccess   // Offered / SignInAgain / NotOffered
masked_email::list(&client) -> Result<Option<Vec<MaskedEmail>>, JmapError>
masked_email::set_state(&client, &id, MaskedState) -> Result<(), MaskedEmailError>
masked_email::create(&client, &NewMaskedEmail::for_site(site, note)?)   // `n`; enabled
masked_email::edit(&client, &id, &Purpose::typed(site, note)?)          // Enter; then with_purpose
masked_email::sent_to(&list, &to, &cc) -> Option<&MaskedEmail>
cache.masked_emails(account_id) / cache.save_masked_emails(account_id, list)
setup::verify_reauth(&account_id, grant) // M's sign-in offer: only the account's own mailbox
setup::save_reauth(reauth)

// Contacts (#179): nothing sent where not offered
contacts::sync(&client, &cache, &account_id)   // when folders load
contacts::typing(&field) / complete(&field, &contact)   // the entry being typed; fill one in
cache.suggest_contacts(account_id, typed, limit) / cache.contacts(account_id)
contacts::offered(&client) / matches(&contact, typed)   // `C`

// Push (replaces IMAP IDLE)
push::watch(&client, &EventSourceConfig, on_change) -> PushStop   // listens again by itself; Reconnect or Poll

// Session
session::JmapSession::connect(&config) -> Result<(JmapSession, JmapClient)>
```

### Connection Health & Reconnect
EventSource (SSE) replaces IMAP IDLE. Each account's watcher runs core's `push::watch`, which listens again by itself after a drop, and reports each time a stream opens as a change, so a refresh catches what changed while it was down (#257) or before a new watch opened (#297); it stops only to reconnect (a refused stream: `handle_failure`) or to poll (no push: `spawn_poll` refreshes every minute and watches again after 15 min). Every other failure (connect, folder and thread sync, load more, conversations, flag and move) carries a core `Failure` to `handle_failure` (`watch.rs`), which does what core's `policy::respond` says (#17): reconnect after `policy::reconnect_delay` (5s → 15s → 30s → 60s), stop and say so for a rejected credential, reload folders on `Resync`, retry a sync that failed with `RetryLater` (core `SyncRetry` per account: a routine refresh after its wait, unless folders synced since; #146), or only show it.

## Known Limitations

- Pages of 50 threads (`THREAD_PAGE_SIZE`); older pages load at the last row
- Attachments are added by typed path (Ctrl-A); there's no file picker or path completion
- Ctrl-S queues the message in the outbox; offline it waits and goes when the account reconnects. While anything waits or failed, an Outbox row sits under the folders: `r` retry, `e`/Enter edit (back to a draft), `d` discard

## Dependencies

| Crate | Purpose |
|-------|---------|
| neverlight-mail-core | JMAP email engine (query, send, push, cache, config) |
| ratatui | TUI framework |
| crossterm | Terminal backend (raw mode, alternate screen, mouse, events) |
| ratatui-textarea | Multiline text editor for compose body |
| ratatui-image | Inline image rendering (Sixel, Kitty, iTerm2, halfblocks) |
| neverlight-mail-html-view | The HTML view helper's protocol and client (the original, #36) |
| image | Image decoding (PNG, JPEG, GIF, etc.) |
| tokio | Async runtime |
| futures | Stream utilities |
| anyhow | Error handling |
| log / env_logger | `RUST_LOG` logging |

## Credentials

Same as neverlight-mail — env vars or config file:
```bash
export NEVERLIGHT_MAIL_JMAP_TOKEN=your-app-password
export NEVERLIGHT_MAIL_USER=you@example.com
```

Or its own `~/.config/neverlight-mail-tui/config.json` and keyring entries
(service `neverlight-mail-tui`): nothing is shared with the desktop app
(#377). `config::use_tui_home` comes first in `main`; `accounts.rs` copies
the accounts it used to share (once), asks at start about each account that
can't sign in or whose mailbox it can't tell (core `ConfirmMailbox`), and has the `accounts`, `accounts add` and `accounts remove`
commands. All signed-in accounts connect on startup.
