# Claude Context: Neverlight Mail (COSMIC Desktop)

**Last Updated:** 2026-03-08

## What This Is

Neverlight Mail is a COSMIC desktop email client built on:
- **libcosmic** (git, pinned `rev` in `Cargo.toml`) — COSMIC UI framework (iced fork). Bump deliberately: change the rev, `cargo update -p libcosmic`, fix the fallout in one commit.
- **neverlight-mail-core** — JMAP-native headless email engine (RFC 8620/8621). See [crates/core/CLAUDE.md](../../crates/core/CLAUDE.md) for engine internals.

Target provider: Fastmail. Should work with any RFC 8620/8621 compliant JMAP server.

**This is a JMAP-only client.** No IMAP, no SMTP, no melib. Sending uses JMAP `EmailSubmission/set`, not SMTP. Push uses JMAP EventSource SSE, not IMAP IDLE.

## Read First

- `docs/code-conventions.md` (repo root) — Code style, state modeling, error handling. **You must follow this.** It is shared across the workspace and defines how we write Rust in this project: enums over boolean flags, `let-else` over nested `if let`, match once at the boundary, warnings are errors, no dead code, no `#[allow(...)]` without discussion.
- `crates/core/CLAUDE.md` — Engine architecture, JMAP design rationale.

## Source of Truth

Use this file for architecture and implementation context only.

- User-facing behavior (features, setup, limitations): see [README.md](README.md)
- Provider-specific guidance and caveats: see files under [`docs/`](docs/)

## Architecture

- **neverlight-mail-core** (`crates/core`) — Headless JMAP engine (zero COSMIC deps). Library crate.
- **neverlight-mail** (`apps/cosmic`) — COSMIC desktop GUI. Binary crate, depends on neverlight-mail-core.

```
apps/cosmic/                        (GUI binary crate; workspace root is ../../)
├── Cargo.toml
├── src/
│   ├── main.rs                    — Entry point, env_logger init; a mailto: argument as the Flags; on
│   │                                Linux run_single_instance (libcosmic `single-instance`, Linux-only)
│   ├── dnd_models.rs              — DraggedFiles, DraggedThread (COSMIC DnD types)
│   ├── app/
│   │   ├── mod.rs                 — Application trait impl (delegates), update dispatcher, status helpers
│   │   ├── init.rs                — Startup: cache, layout, the model, connect accounts (connect_account);
│   │   │                            `AppModel::build` is the model alone (tests: actions/moves_tests.rs)
│   │   ├── subscriptions.rs       — Keys (shortcut(), KEYS: the TUI's, #12), push streams, history sync,
│   │   │                            periodic refresh
│   │   ├── view.rs                — Main window (panes, status bar, file drop) and the dialog over it
│   │   ├── accounts.rs            — Account state management, folder revalidation
│   │   ├── actions/               — mod.rs: flag handlers (toggle read/star) and the action messages;
│   │   │                            moves.rs: moves (trash, archive, drag to a folder), queued per
│   │   │                            account, put back where they came from on failure (moves_tests.rs)
│   │   ├── body.rs                — Body/attachment viewing handlers
│   │   ├── compose.rs             — Compose handlers + quote/forward helpers
│   │   ├── drafts.rs              — Drafts: autosave, push, close/discard, Send queues, Edit draft (#10)
│   │   ├── outbox.rs              — Outbox (#11): drains (after folder sync, a queue, at the next
│   │   │                            attempt), each account's list, Retry / Edit / Discard
│   │   ├── folders.rs             — Folders (#331, core `folders`): one dialog (`FolderDialog`) to create,
│   │   │                            rename or delete, open until the server answers. A delete waits for
│   │   │                            the account's move under way and holds the next ones back
│   │   │                            (`mutation_in_flight_accounts`); the selected folder's selects the
│   │   │                            Inbox first
│   │   ├── layout.rs              — Pane layout persistence
│   │   ├── mailto.rs              — `mailto:` links (#330, core `mailto`): the app's argument (desktop entry
│   │   │                            `%u`), a second launch's over D-Bus (`dbus_activation`: the `mailto` action
│   │   │                            or Open), a followed link (`follow_link`: mail to compose, the web out).
│   │   │                            The link waits in `pending_mailto` for any dialog and for setup;
│   │   │                            `update` runs `deliver_pending_mailto` after every message, so it
│   │   │                            opens after compose closes with its draft taken; Bcc fills Bcc
│   │   │                            (#350), named in the status; other fields left out, said there too
│   │   ├── navigation.rs          — Keyboard nav, triage keys on the selection (not while a dialog is open),
│   │   │                            the `?` key list; load more at the last row
│   │   ├── original.rs            — The original HTML (#36) through the HTML view helper
│   │   │                            (crates/html-view): a card's Show original or `O` opens the
│   │   │                            dialog (ui/original.rs): the helper's snapshot, 800 CSS px
│   │   │                            at 2x, decoded and cut into 2048-row strips off the main
│   │   │                            loop (`cut`, tested: GPU textures have a size limit), a
│   │   │                            remote-content banner, the links; Open in a window then
│   │   │                            shows it in the helper's window, remote as it was (the card
│   │   │                            offers Load remote content while a window is open). One
│   │   │                            `Showing` at a time, a `cosmic::task::stream` each: core
│   │   │                            `email::get_original`, `Helper::start`, `Show`, then
│   │   │                            `Remote` in and snapshots, links and `closed` out; events
│   │   │                            read on their own task (select!-safe); dropped: closed.
│   │   │                            Esc closes the dialog; triage keys don't act under it
│   │   ├── trusted.rs             — Trusted senders (#215, core `trust`): each account's list in
│   │   │                            `cosmic.json` (`ClientPrefs.trusted_senders`; a removed account's
│   │   │                            goes with it). A body that loads (`ConversationBodyLoaded`) asks
│   │   │                            `request_inline`: for a trusted From, `Load` fetches the original
│   │   │                            (core `get_original`), core `decide`s (DMARC from the account's own
│   │   │                            server), and a helper of its own draws one snapshot (`snapshot`,
│   │   │                            30 s at most; original.rs's `decode` cuts it), shown in the card
│   │   │                            (ui/trusted.rs `card_body`) with its links; else the text and why.
│   │   │                            `InlineOriginals` by account/email, a token and an abort handle
│   │   │                            per load: replacing or dropping a card's state aborts its load
│   │   │                            and kills its helper (the helper draws remote content before the
│   │   │                            result returns, so a stale load must not run on), and only the
│   │   │                            latest result lands. Show as
│   │   │                            text holds for the opening; a trust change (`set_trust`, saved by
│   │   │                            `handle_trust`) decides the account's loaded cards again; pruned
│   │   │                            with the conversation (`prune_inline`). Settings lists each
│   │   │                            account's, a dropdown each (`ui::trusted::picker`)
│   │   ├── rules/                 — Sorting rules (#339, core `rules`): mod.rs, `SortingRules`: core
│   │   │                            `Looks`: each account's last look (core `load`, after each folder
│   │   │                            sync; a failed look keeps the last), the home it settles, and
│   │   │                            the rules published on a tokio `watch` that every email sync reads: the
│   │   │                            selected folder's (`sync_threads_task`; the sync and the sort aren't
│   │   │                            aborted, since a sync reports what it created once) and, while there
│   │   │                            are rules, one per other account (`sort_new_mail`). Syncs wait (30 s
│   │   │                            at most) until every connecting account has been looked at once, so
│   │   │                            mail from while the app was closed is sorted. What a rule couldn't do
│   │   │                            goes to the status (`SyncMessagesComplete.sorted`, `RulesMsg::Sorted`).
│   │   │                            The rules' folder is left out of the folder lists
│   │   │                            (`without_rules_folder`). editor.rs: the dialog's copy (`RulesDialog`:
│   │   │                            `draft`, `base`; core's `rules::Edit`s, and the dropdowns' places), Save over the account's version (a first
│   │   │                            save picks the account); refused: the edit kept, the accounts looked
│   │   │                            at again, Revert shows theirs. Opened from Settings
│   │   ├── search.rs              — Search (#222, core `search`): `SearchState`; every change of
│   │   │                            the bar runs the cache's search (and `suggest` when it finds
│   │   │                            nothing: "Did you mean" under the bar), Enter asks each server
│   │   │                            (`SearchQuery::accounts`, core `email::search_account`, a task
│   │   │                            per account once the cache has answered) into core's `Results`;
│   │   │                            the Sort dropdown (`ORDERS`), "Load more" for the next pages;
│   │   │                            `OPERATORS` in the `?` list
│   │   ├── notify.rs              — New-mail notices (#329): core's `NewMailWatch` (per account) at each folder
│   │   │                            sync, less this client's own moves and marks; sent over D-Bus by ashpd's zbus
│   │   ├── settings.rs            — Settings (#325): the sidebar's Settings button opens a dialog;
│   │   │                            when an opened conversation is marked read (core `MarkRead`),
│   │   │                            COSMIC's own, saved in `cosmic.json` (core `ClientPrefs`);
│   │   │                            `mark_read_wait` is the body timer's wait
│   │   ├── setup/                 — Setup: form.rs (messages to core's model; sign in, finish), oauth.rs
│   │   │                            (browser sign-in → grant), dialog.rs (the dialog view, by step)
│   │   ├── types/                 — The app's types by domain: model.rs (AppModel), message.rs (Message),
│   │   │                            phases.rs, account.rs (AccountState), list.rs, actions.rs
│   │   ├── vacation.rs            — The auto-reply (#178, core `vacation`): read after each folder
│   │   │                            sync (`AutoReplyState`, a sidebar line while on); the account
│   │   │                            header's reply button opens a dialog on core's `VacationForm`
│   │   ├── masked_email/          — Masked Email (#177, core `masked_email`): mod.rs, each account's
│   │   │                            list (`MaskedEmails`: cache, then the server after each folder
│   │   │                            sync; a read sent before a change is dropped, `masked_reads`,
│   │   │                            core `ReadGuard`, #256, and cached only when applied); the dialog's messages (`MaskedMsg`: disable, enable,
│   │   │                            delete after a confirm, copy, edit a row's site and note in
│   │   │                            place, edit.rs, #250); `SignInAgain` opens core's re-auth
│   │   │                            dialog with `ReauthReason::MaskedEmail` for its caption.
│   │   │                            create.rs: New address (core `NewMaskedEmail::for_site`), listed,
│   │   │                            highlighted and copied
│   │   ├── contacts/              — Contacts (#179, core `contacts`): mod.rs, each account's address
│   │   │                            books synced after its folders (one sync at a time,
│   │   │                            `ContactsSyncing`); compose's To and Cc suggest while typing
│   │   │                            (`Suggestions`, a click or Enter fills in `Name <address>, `).
│   │   │                            book.rs: the address book dialog (sidebar button where the
│   │   │                            server offers contacts), filtered by core `contacts::matches`;
│   │   │                            Write opens compose to one
│   │   ├── sync.rs                — Connection/sync/folder handlers
│   │   ├── sync_apply/            — Sync results, one file per domain: connection.rs (connect, fail,
│   │   │                            reconnect), folders.rs (folder lists, refresh), messages.rs
│   │   │                            (message sync results), thread_list.rs (pages, selection)
│   │   └── watch.rs               — JMAP EventSource push + event handlers
│   └── ui/
│       ├── sidebar.rs             — Folder list + diagnostics panel
│       ├── message_list.rs        — Thread rows + load more; while searching: the bar, "Did
│       │                            you mean", Sort, the snippet (matches bold, the preview under)
│       ├── outbox_list.rs         — An account's outbox in the list pane; the sidebar row's label
│       ├── message_view.rs        — Conversation pane (one card per email) + row toolbar; a card
│       │                            sent to a masked address gets a "Masked:" line and Manage…;
│       │                            each loaded card has Show original (and Load remote content
│       │                            while its window is open)
│       ├── original.rs            — The original's dialog: banner, the page's strips, links
│       │                            (`links`, shared with the cards), Close and Open in a window
│       ├── trusted.rs             — A card's Trust sender dropdown (`card_picker`, one-address From
│       │                            only) and its body: the original inline (banner, strips, links)
│       │                            or the text, with why when the original was asked for
│       ├── folders.rs             — A folder's right-click menu, the header's New folder button, the dialog
│       ├── rules.rs               — The sorting rules' dialog: where they're kept (or why none run),
│       │                            each rule (name, account, all/any, conditions, actions), core's
│       │                            problems, Save / Revert
│       ├── contacts.rs            — The address book dialog: search, then names and addresses with Write
│       ├── masked_email.rs        — The Masked Email dialog: New address, the list, or the sign-in offer
│       └── compose_dialog.rs      — Compose/reply/forward dialog
```

**Import conventions:** GUI code imports from `neverlight_mail_core::` (config, client, email, mailbox, models, store, etc.) and `crate::` (dnd_models, app, ui). Core re-exports key types (`EmailId`, `MailboxId`, `Flags`, `FlagOp`) so the GUI uses string-based IDs throughout.

**ID types:** All identifiers are strings. `email_id: String` (JMAP Email ID), `mailbox_id: String` (JMAP Mailbox ID), `thread_id: Option<String>` (JMAP Thread ID), `account_id: String` (local UUID). No u64 hashes anywhere.

## Design Principles

### Split by direction, not by feature
Organize modules by *who calls whom*, not by domain noun. The app layer dispatches messages to handler modules (`sync.rs`, `actions.rs`, `compose.rs`, etc.) that each own a slice of the update logic. The core layer provides services (`email`, `mailbox`, `submit`, `store`) that handlers call into. UI modules are pure view functions that take state and return elements. No layer reaches upward.

### JMAP-only, no protocol abstraction
There is no `MailBackend` trait, no `MailSession` enum, no protocol dispatch. The app talks directly to `JmapClient`. If you need IMAP, use the `main` branch.

### Push arg lists into request/command structs
When a function takes 4+ related parameters, collapse them into a struct. `CacheCmd` already does this for store operations.

### Friction-driven polish
Only fix things that annoy you while actually reading mail. One commit per annoyance. This prevents rewrite spirals and keeps effort proportional to real pain.

## Key Design Decisions

### COSMIC Task Pattern
COSMIC's `Task<M>` is `iced::Task<cosmic::Action<M>>`. You cannot use `Task::perform()` directly with app messages. Use `cosmic::task::future()` instead:
```rust
cosmic::task::future(async move {
    let result = neverlight_mail_core::mailbox::fetch_all(&client).await;
    Message::SyncFoldersComplete { account_id, epoch, result }
})
```

### Connection Flow
```
init() → resolve_all_accounts() → JmapSession::connect(&config)
  → AccountConnected(Ok(JmapClient)) → fetch_all(&client)
    → SyncFoldersComplete(Ok) → auto-select INBOX
      → sync_email_changes + threads_page(None, max(50, listed)) → SyncMessagesComplete(Ok(page))

SelectFolder(i) → cache.load_threads (ThreadsLoaded, First) + sync task (SyncMessagesComplete)
LoadMoreThreads → threads_page(after: last row's cursor) → ThreadsLoaded(After)
OpenThread(i) → cached_conversation, then load_conversation (ConversationLoaded Cache/Server)
  → per email: cache.load_body || get_body → ConversationBodyLoaded
```

### Core API Surface (what the GUI calls)
```rust
// Folders
mailbox::fetch_all(&client) -> Result<Vec<Folder>>
mailbox::find_by_role(&folders, "trash") -> Option<String>  // returns mailbox_id

// Messages
sync::sync_email_changes(&client, &cache, &account_id) -> Result<EmailChanges>
threads::threads_page(&client, &cache, &account_id, &mailbox_id, after, limit) -> Result<ThreadPage>
threads::cached_conversation / load_conversation(..., &thread_id, &viewed_mailbox_id) -> Result<Vec<MessageSummary>>
threads::thread_flag_changes(&thread, op) -> Vec<ThreadEmail>   // for the optimistic update
threads::set_thread_flag(&client, &cache, &thread, op) -> Result<()>
threads::move_thread(&client, &cache, &thread, &to_mailbox_id) -> Result<()>
email::get_body(&client, &email_id) -> Result<(String, String, Vec<AttachmentData>)>

// Drafts and sending (#10; app/drafts.rs). Compose is always a draft; Send
// queues it in the outbox (app/outbox.rs), Close keeps it, Discard deletes it.
CacheHandle::save_draft / set_draft_attachments / discard_draft
drafts::push(&client, &cache, &draft_id, &drafts_mailbox) -> Result<Option<PushOutcome>>  // notice: AlreadySent / ChangedElsewhere (#296), shown
drafts::discard / drafts::resume / drafts::push_pending (after folders load)
drafts::outbox::queue / drain / retry / unqueue / list   // Send queues; drains send (#11)
submit::get_identities(&client) -> Result<Vec<Identity>>

// Auto-reply (#178; app/vacation.rs): None when the account's server doesn't offer one
vacation::get(&client) -> Result<Option<VacationResponse>, JmapError>
vacation::set(&client, &VacationResponse) -> Result<(), VacationError>
VacationForm::new(&v) / form.response(&was)   // local YYYY-MM-DD days
VacationResponse::summary() -> Option<String>   // while on: "replying until 2027-01-03"

// Masked Email (#177; app/masked_email.rs): nothing sent where not offered
masked_email::access(&auth, &client) -> MaskedEmailAccess   // Offered / SignInAgain / NotOffered
masked_email::list(&client) / set_state(&client, &id, MaskedState)
masked_email::create(&client, &NewMaskedEmail::for_site(site, note)?)   // enabled; site → origin
masked_email::sent_to(&list, &to, &cc) -> Option<&MaskedEmail>
CacheHandle::masked_emails / save_masked_emails

// Push (replaces IMAP IDLE)
push::watch(&client, &EventSourceConfig, on_change) -> PushStop   // listens again by itself; Reconnect or Poll

// Session
session::JmapSession::connect(&config) -> Result<(JmapSession, JmapClient)>
```

### Optimistic Updates & Rollback
Flag toggles and moves act on a thread row (its emails in the listed mailbox), apply immediately in the UI, then confirm with the server async. On failure the UI reverts:
- **Flags:** the row is updated with `ThreadSummary::apply_flag_changes(thread_flag_changes(..))`. `FlagOpComplete` carries `rollback` (the changed emails' pre-op flags); failure applies it back.
- **Moves:** `begin_move` takes the row out (`remove_thread_optimistic()`, which also hides it in a search's `Results`) and stashes a `MovedRow` in `pending_move_restore` keyed by `ThreadIdentity`: the row, its index and the list it left (`ShownList`: the search, or a folder). `MoveOpComplete(Err)` puts it back only if that list is still on screen (`shown_list()`, the view's order: Outbox, search, folder): in a search the results unhide it, in a folder it goes back at its index unless a reload listed it already; either way it's selected. JMAP `Email/set` is atomic — no postcondition refetch needed (unlike IMAP MOVE).
- **Selection:** `remove_thread_optimistic` decrements selection when the removed row was above, clamps when it was the selected row, and clears the conversation only when needed.

### Lane Epochs (Stale Apply Protection)
Async completions carry lane epochs so stale results are dropped instead of mutating current state:
- **Folder lane:** `ThreadsLoaded { account_id, mailbox_id, load: First | After(cursor), epoch, ... }`
- **Message lane:** `SyncMessagesComplete { account_id, mailbox_id, epoch, ... }`
- **Search lane:** `SearchCacheLoaded { epoch, .. }` and `SearchServerLoaded { epoch, account_id, .. }`
- **Flag lane:** per-row latest epoch tracked in `pending_flag_epochs`
- **Mutation lane:** per-row latest epoch tracked in `pending_move_epochs`
- **Conversation lane:** `ConversationLoaded` / `ConversationBodyLoaded` carry `body_epoch` and the thread ID

When epoch/context mismatch is detected, the apply is ignored and `stale_apply_drop_count` increments.

Lane operations also use explicit abort handles for supersession:
- `search.aborts` cancels the cache's and the servers' tasks when a newer search or order starts
- `folder_abort` cancels superseded cache TOC loads
- `message_abort` cancels superseded message fetches
- `body_abort` cancels superseded body fetches

### Refresh Lane Coalescing
`Refresh(Urgency)` asks core's `RefreshGate` (`refresh_gate`, #17):
- while a refresh runs, a request queues one rerun instead of overlapping
- when the current refresh finishes (`refresh_accounts_outstanding` drains), `finish_refresh` returns `RunQueued` if one was asked for, and it runs (forced)
- `Routine` requests (the 5-minute timer) within 1.5 s of the last start are dropped; F5, the status pill, push changes and `Resync` are `Forced`
- each refresh schedules a `RefreshWatchdog(ticket)` at the gate's stuck time (90 s); if it's still running, a forced request restarts it and the bumped `refresh_epoch` drops its late results

### Selection Revalidation
The list is keyed by thread ID. A page that replaces the list (`replace_threads`) keeps the selection on the same thread if it is still listed, else clears it and the conversation. Appended pages (`append_threads`) apply only if the list still ends at their cursor, and skip threads already listed.

### Domain Phase
App state tracks domain phase explicitly via `Phase`:
- `Idle`, `Loading`, `Refreshing`, `Searching`, `Error`

Handlers update phase during mailbox loads, refresh, search, and failure paths so snapshot consumers can render from state instead of inferring from ad hoc flags.

### Setup Dialog
Core's `SetupModel` (`crates/core/src/setup/`) owns validation, signing in and saving; the dialog maps widget events to `SetupInput`s and does what each `SetupTransition` asks. A new account (`Full`) takes two steps (#128): sign in (JMAP Session URL, then a browser sign-in or username and token; `Verify` runs core's `setup::verify` and its answer comes back as `SetupVerified`), then confirm the label and From addresses the server suggested and Save. A wrong URL or token stays on sign-in; nothing is saved until Save. `TokenOnly` (re-enter a token) and `Edit` save in one step. `Edit` carries how the account signs in (`SignsIn`): a browser account edits only its label and addresses, so the dialog shows its URL and username disabled and no token field (`editable_fields`, #154); `Reauth` is the browser button; core checks that its grant opens the account's own mailbox (`VerifyReauth` runs `setup::verify_reauth`, answered as `SetupReauthVerified`), then saves it (`save_reauth`). When core can't tell whose mailbox a sign-in or a connect opened, the dialog asks (`SetupModel::question`, `question_dialog`); Cancel changes nothing. A finished setup reads the saved account back (`resolve_all_accounts`) and connects it.

## Sharp Edges: Wayland / COSMIC DnD

These are hard-won lessons. Do not re-learn them.

**Dialog overlays don't support DnD.** COSMIC's `dialog()` renders as a modal overlay. Widgets inside overlays don't call `drag_destinations`, so `dnd_destination` widgets placed there are invisible to the Wayland compositor. Files snap back to the file manager with no error. Fix: DnD destinations must live in the main `view()`, never inside `dialog()`.

**File managers use the xdg document portal, not `text/uri-list`.** On Wayland, dragged files arrive as `application/vnd.portal.filetransfer` with a transfer key. You must chain `.on_file_transfer()` on `dnd_destination` and resolve paths via `ashpd::documents::FileTransfer::retrieve_files(key)`. The `text/uri-list` codepath exists as fallback for X11/non-portal apps only.

**Portal pieces are Linux-only.** libcosmic compiles `cosmic::dialog` and `on_file_transfer` only where the XDG portal exists, so the file picker, `ComposeFileTransfer*` and `ashpd` sit behind `cfg(target_os = "linux")`. macOS builds of this crate exist only so the workspace checks there; attaching is disabled on them.

**Current DnD architecture:**
- File drop `dnd_destination` wraps the entire `view()` output in `app/mod.rs`
- Portal path: `ComposeFileTransfer(key)` → `ComposeFileTransferResolved(paths)` → `ComposeAttachLoaded`
- URI-list fallback: `ComposeFilesDropped(DraggedFiles)` → parse → `ComposeAttachLoaded`
- Thread-to-folder: `dnd_source` on thread rows (`DraggedThread`), `dnd_destination` on sidebar folders (both in main view, works fine)
- `actions/moves.rs` has shared `remove_thread_optimistic()` + move intents for Trash/Archive/DnD moves

## Connection Health & Reconnect

**Push stream lifecycle:** JMAP EventSource (SSE) replaces IMAP IDLE. Each connected account whose `push` is `Listening` gets a `push_watch_stream` subscription running core's `push::watch`, which listens again by itself after a drop, and reports each time a stream opens as a change, so a refresh catches what changed while it was down (#257) or before a new watch opened (#297) (#17). It ends only with `PushReconnect` (the stream was refused: `handle_failure` reconnects) or `PushPoll` (no push: the account is `Polling`, a `poll_stream` subscription sends `PollTick` every minute, a routine refresh, and after 15 min the account goes back to `Listening`, which tries push again). A new session always starts `Listening`.

**History sync:** opt-in per account (`history_sync` in its config). An account that opts in, once connected with folders, gets a `history-sync-{account_id}` subscription that runs `backfill::sync_history` once; it runs again after a reconnect. It pauses while a refresh is in flight and emits no messages.

**Defenses (sync.rs, watch.rs):**
- Every failure (connect, folder and message sync, load more, conversations and their bodies, flag and move) goes through `handle_failure` (`accounts.rs`), which does what core's `policy::respond` says (#17): reconnect with `policy::reconnect_delay` (5s → 15s → 30s → 60s; the counter resets on success), open the setup dialog for a rejected credential and stop retrying, refresh on `Resync`, retry a sync that failed with `RetryLater` (core `SyncRetry` per account: `Message::SyncRetry` after its wait, a routine refresh unless folders synced since; #146), or only show it
- Stuck refresh: the gate's watchdog (above) restarts it

**neverlight-mail-core boundary:** Connection health *decisions* (what a failure calls for, the backoff) are core's `policy` (#17), shared by all three apps; the tasks that carry them out (timers, subscriptions, stuck detection) stay here.

**Manual refresh:** F5 triggers `Message::Refresh`. Status pill click sends `Refresh` when Connected, `ForceReconnect` when Error/Disconnected.

**Diagnostics panel** (sidebar, collapsible): per-account connection state + reconnect attempt count, last refresh/sync timing, refresh-in-flight indicator, non-zero anomaly counters only.

## Known Limitations

- **Browser sign-in or a token** — OAuth (the default in setup) or an API token / app password
- **No mailbox management** — create/rename/delete mailboxes not supported
- **Fastmail validated only** — other JMAP providers may work but are untested
- **Drafts (#10)** — compose saves locally 1.5 s after an edit (prefilled reply/forward text isn't one) and pushes to Drafts at most every 30 s; Close saves and pushes; "Edit draft" in a Drafts folder resumes one
- **Outbox (#11)** — Send queues the message; offline it waits and goes once the account's folders sync again. While anything waits or failed, an Outbox row sits under the account's folders, with Retry, Edit and Discard
