# Build Plan: JMAP-Native Engine

**Reference specs:**
- [RFC 8620 — JMAP Core](https://datatracker.ietf.org/doc/html/rfc8620)
- [RFC 8621 — JMAP Mail](https://datatracker.ietf.org/doc/html/rfc8621)
- [Fastmail Developer Docs](https://www.fastmail.com/dev/)

Each phase is independently testable. No phase depends on a GUI.

For cache layer design and invariants, see [cache.md](cache.md).

---

## Phase 0: Scaffold (Done)

What shipped:
- Owned types (`EmailId`, `MailboxId`, `State`, `Flags`, `SyncEvent`, etc.)
- `JmapClient` with batched request transport
- `JmapSession` with capability parsing
- `parse_body()` via mail-parser
- SQLite cache with string IDs throughout

---

## Phase 1: Read Path (Done)

**Goal:** Connect to Fastmail, list mailboxes, query emails, fetch bodies. Read-only mail viewer.

### 1a. Session + Mailbox Discovery

**Module:** `session.rs`, `mailbox.rs`

| RFC reference | Method                     |
|---------------|----------------------------|
| RFC 8620 §2   | Session resource discovery |
| RFC 8621 §2   | Mailbox/get                |

**Implementation:**
- `JmapSession::connect(url, auth)` — session discovery + capability negotiation
- `mailbox::fetch_all(client) -> Vec<Folder>` — `Mailbox/get` with role, sortOrder, counts
- Cache mailboxes via `CacheHandle::save_folders()`

### 1b. Email Query + Get

**Module:** `email.rs`

| RFC reference | Method      |
|---------------|-------------|
| RFC 8621 §4.4 | Email/query |
| RFC 8621 §4.1 | Email/get   |

**Implementation:**
- Batch query+get using result references (RFC 8620 §3.7)
- Map JMAP response → `Vec<MessageSummary>`
- Cache via `CacheHandle::save_messages()`

### 1c. Body Fetch

**Module:** `email.rs`, `parse.rs`, `mime.rs`

| RFC reference | Method                 |
|---------------|------------------------|
| RFC 8621 §4.2 | Email/get (bodyValues) |
| RFC 8620 §6.2 | Blob download          |

**Implementation:**
- Try bodyValues first, fall back to blob download + `parse_body()`
- HTML → markdown via `html-safe-md`
- Cache via `CacheHandle::save_body()`

---

## Phase 2: Write Path (Done)

**Goal:** Modify flags, move messages, delete, send email. Full read-write.

### 2a. Flag Operations

**Module:** `email.rs`

| RFC reference | Method                     |
|---------------|----------------------------|
| RFC 8621 §4.3 | Email/set (keywords patch) |

Uses optimistic local update via the dual-truth flag model (see [cache.md](cache.md#dual-truth-flag-model)).

### 2b. Move + Delete

**Module:** `email.rs`

| RFC reference | Method                       |
|---------------|------------------------------|
| RFC 8621 §4.3 | Email/set (mailboxIds patch) |

### 2c. Send Email

**Module:** `submit.rs`

| RFC reference | Method              |
|---------------|---------------------|
| RFC 8621 §7   | EmailSubmission/set |
| RFC 8621 §6   | Identity/get        |

Sending is pure JMAP — no SMTP. Draft creation + submission in a single batched request. Identity matching via `find_identity_for_address()` (exact → wildcard domain → fallback).

---

## Phase 3: Sync + Push (Done)

**Goal:** Delta sync for efficient updates, push notifications for real-time.

### 3a. Delta Sync

**Module:** `sync.rs`

| RFC reference | Method          |
|---------------|-----------------|
| RFC 8620 §5.2 | Foo/changes     |
| RFC 8621 §4.5 | Email/changes   |
| RFC 8621 §2.5 | Mailbox/changes |

For sync ↔ cache interaction details (email and mailbox changes, coverage, pending-op preservation), see [cache.md](cache.md#sync--cache).

### 3b. State Storage

**Module:** `store/`

State tokens stored in `sync_state` table, keyed by `(account_id, resource)`. See [cache.md](cache.md#tables).

### 3c. EventSource Push

**Module:** `push.rs`

| RFC reference | Method      |
|---------------|-------------|
| RFC 8620 §7.3 | EventSource |

SSE stream over HTTP. On state change → trigger delta sync. Reconnect on drop. Falls back to polling.

---

## Phase 4: Polish (In Progress)

**Goal:** Search, mailbox management, identity selection, error recovery.

### 4a. Server-Side Search (Done)

**Module:** `email.rs`

| RFC reference | Method               |
|---------------|----------------------|
| RFC 8621 §4.4 | Email/query (filter) |

Server-side + local FTS search. Local FTS uses prefix expansion for 3+ char tokens. See [cache.md](cache.md#message_fts).

### 4b. Mailbox Management (Done)

**Module:** `mailbox.rs`

| RFC reference | Method      |
|---------------|-------------|
| RFC 8621 §2.4 | Mailbox/set |

Create, rename, destroy mailboxes.

### 4c. Multi-Identity (Done)

**Module:** `submit.rs`

Identity selection via `find_identity_for_address()` with wildcard domain support.

### 4d. Error Recovery (Done)

**Module:** `client.rs`, `sync.rs`, `email/flags.rs`

- `cannotCalculateChanges` → full resync
- HTTP error propagation via `JmapError`
- Retry with exponential backoff on transient transport errors (`client.rs`)
- `NotFound` detection on flag/move/destroy — evicts ghost messages from cache when another client has deleted them

### 4e. OAuth (Done — extracted)

OAuth implementation extracted to standalone crate `neverlight-mail-oauth`. See that crate's README for details. Mail-core calls `neverlight_mail_oauth::refresh_access_token()` from `session.rs` with scope `"urn:ietf:params:oauth:scope:mail"`.

---

## Phase 5: Threads + Lazy Loading (In progress, 2026-12-06)

**Goal:** a message list that is a list of conversations, pages correctly
while mail arrives and moves, loads older mail from the server on demand, and
opens a conversation in full. MVP first: correct and operational in all three
frontends before any polish (no reply trees, no per-folder toggles, no
progress chrome).

### Decisions

| Question | Decision |
|---|---|
| Conversation display | **Flat**, chronological. No reply tree. `thread_depth` is removed. |
| List unit | **Threads only.** One row per thread, every mailbox. No unthreaded mode. |
| Background backfill | **Opt-in**, per account, default off. On-demand paging covers normal use. |
| Delta source of truth | `Email/changes` stays. No `Email/queryChanges`. |

### Problems this replaces

1. **Threading doesn't work.** `thread_depth` is never computed (always 0), so
   every message is a "root" in COSMIC and the TUI: collapse hides nothing,
   and every member of a thread shows a `▶ (n)` indicator. The only threading
   is the `MAX(timestamp) OVER (PARTITION BY thread_id)` ordering in
   `do_load_messages`.
2. **Conversations are incomplete.** `load_thread` reads only cached messages
   in the mailboxes the caller passes. Sent replies and any unbackfilled
   history go missing without any sign.
3. **Cache paging is unstable.** `LIMIT/OFFSET` over message rows: new mail
   shifts offsets, and page boundaries split threads. Only COSMIC has
   "load more", and it reads cache only: when it runs out of cache it shows a
   false end of list instead of asking the server.
4. **Backfill leaves gaps.** `backfill_batch` pages the server by `position`.
   Archiving or deleting moves messages out, which shifts later messages down,
   so the next batch skips them. This is common in an inbox. Head sync's
   prune gate (`position > page_size`) and the different page sizes (50 core
   and backfill, 200 in FFI and TUI) depend on the same broken positions.

### 5a. Thread list fetch (one round trip)

**Module:** `email/thread_page.rs`

One request, chained with result references (the RFC 8621 §4.10 example
pattern):

1. `Email/query` with `filter: { inMailbox }` (plus `before` for older pages),
   `sort: receivedAt desc`, `collapseThreads: true`, `position: 0`, `limit`
2. `Email/get` with `#ids` from step 1 and `properties: ["threadId", "receivedAt"]`
3. `Thread/get` with `#ids` = `/list/*/threadId` from step 2
4. `Email/get` with `#ids` = `/list/*/emailIds` from step 3 and
   `SUMMARY_PROPERTIES`

The result is every email of every thread on the page, across mailboxes,
saved with the existing junction-table save. Thread membership never needs
separate sync: an email's `threadId` is immutable, so `Email/changes` covers
it.

Older pages filter by `receivedAt` (`before: oldest + 1s`), not by `anchor`.
With `collapseThreads`, an anchor must be the thread's current representative
email. A new reply to the oldest thread changes its representative, and the
next page fails with `anchorNotFound`, which would happen routinely. The
`+ 1s` re-fetches the boundary second (an idempotent upsert), so a page
ending partway through a run of identical timestamps doesn't skip the rest of
that run. A thread whose newest in-mailbox email is above the boundary can
come back again, represented by an older email. That's harmless: the cache
lists it once, at its true position.

### 5b. Coverage instead of backfill positions

**Module:** `store/coverage_queries.rs` (replaces `backfill_queries.rs` in step 4)

Per `(account_id, mailbox_id)`:

```
mailbox_coverage(
  account_id, mailbox_id,
  oldest_email_id TEXT,      -- NULL only for an empty mailbox
  oldest_received_at INTEGER,
  reached_end INTEGER,       -- server returned fewer than limit
  PRIMARY KEY (account_id, mailbox_id)
)
```

Invariant: the cache holds every thread with an email in this mailbox
received at or after `oldest_received_at`. Delta sync keeps the range current
(it adds new mail at the top and handles moves and deletes inside the range).
`before` paging extends the range at the bottom without gaps. While the server
has more, `load_threads` lists nothing below the mark: an old email that
arrived by delta (moved in from Archive) waits until its neighbours are
fetched, so a later page never has to insert above rows already shown.

- Head sync on an uncovered mailbox: fetch the head page, set coverage to its
  oldest email.
- `cannotCalculateChanges` (global `Email` state): clear every mailbox's
  coverage and its junction rows, then re-head the mailbox being viewed.
  Messages stay in `messages` (bodies survive) until their junction rows are
  rebuilt or an orphan sweep removes them. This is rare and blunt, and it is
  correct.
- `Populated:{mailbox_id}` sync-state keys are replaced by a coverage row
  being present. `backfill_progress` and the prune-skip rule are removed.

### 5c. Thread summaries from cache, keyset paging

**Module:** `store/thread_queries.rs`, `models.rs`

New model:

```rust
pub struct ThreadSummary {
    pub account_id: String,
    pub thread_id: String,
    pub latest: MessageSummary,   // newest email of the thread in this mailbox
    pub message_count: u32,       // whole conversation, excluding Trash/Junk
    pub unread_count: u32,        // in this mailbox
    pub is_starred: bool,         // any message in the thread
    pub has_attachments: bool,    // any message in the thread
    pub participants: Vec<String>,// distinct senders, newest first (cap ~4)
}

pub struct ThreadCursor { pub latest_ts: i64, pub thread_id: String }
```

`load_threads(account, mailbox, after: Option<ThreadCursor>, limit) -> ThreadPage`:
`GROUP BY thread_id` over the junction table, ordered by
`(MAX(timestamp) DESC, thread_id)`, with `WHERE (latest_ts, thread_id) < cursor`
(keyset, no OFFSET). Messages with no `thread_id` don't happen with JMAP; treat
`email_id` as the thread id if they do.

`ThreadPage` carries a `PageEnd` enum, not a boolean:
`More(ThreadCursor)` / `NeedsFetch(ThreadCursor)` / `End`.
`NeedsFetch` means the cache ran out before `limit` and coverage hasn't
`reached_end`.

A thread that gets new mail while you scroll jumps to the top, above the
cursor. Frontends dedupe by `thread_id` when they apply a page.

Plain SQL `GROUP BY` first. A materialized thread table only if profiling
shows it's needed.

### 5d. Engine paging entry point

**Module:** `sync.rs` (or new `paging.rs`)

```rust
pub async fn threads_page(client, cache, account_id, mailbox_id,
                          after: Option<ThreadCursor>, limit) -> Result<ThreadPage, JmapError>
```

1. `load_threads` from cache.
2. `NeedsFetch`: run 5a (`Head` if uncovered, else
   `OlderThan(coverage.oldest.received_at)`), save it, load again from cache,
   return.
3. Otherwise return the cache result.

This is the only paging call frontends make. Head refresh stays
`sync_emails` (delta), followed by `threads_page(after: None)`.

### 5e. Opening a conversation

**Module:** `email/` (new `thread.rs`), `store/search_queries.rs`

`load_conversation(account, thread_id) -> Vec<MessageSummary>`:

1. `Thread/get` → `emailIds`
2. `Email/get` (summaries) for any IDs not cached, and save them
3. Return all of them, timestamp ascending, excluding Trash/Junk unless the
   mailbox being viewed is Trash or Junk

This replaces `load_thread(thread_id, mailbox_ids)` and the mailbox-ID CSV the
FFI takes today. Bodies still load lazily per message, as now.

### 5f. Opt-in backfill

**Module:** `backfill.rs`, `config.rs`

- Per-account config: `history_sync: Off | On { max_per_mailbox: Option<u32> }`,
  default `Off`.
- `backfill_batch` becomes "call 5a `OlderThan` the coverage mark" in a loop.
  Inbox and Sent go first. No separate position state.
- Frontends start the loop only when the account opts in. macOS currently
  starts it unconditionally on launch (`MailState+Lifecycle.swift`), and that
  changes.

### 5g. Frontends (same commit as the API change)

- **FFI:** expose `threads_page`, `load_conversation`, `ThreadSummary`,
  `ThreadCursor`, and `PageEnd`. Remove `load_cached_messages`,
  `load_thread(csv)`, and the fixed `200` page size.
- **COSMIC, TUI, macOS:** the list renders `ThreadSummary` rows. Opening a row
  opens the conversation. "Load more" or near-bottom scroll calls
  `threads_page` with the cursor. Delete client-side threading:
  `apps/tui/src/threading.rs`, COSMIC `thread_sizes`, `collapsed_threads`,
  `visible_indices`, `messages_offset`, and the `threadDepth` indent in
  macOS.
- Flag and move actions on a thread row apply to the thread's emails in that
  mailbox. Move is the archive/trash case. For flags, "mark read" marks every
  email in the thread read.

### Build order

1. ~~5a + 5b + 5c, with cache unit tests. No frontend change yet.~~ Done
   2026-12-06: `email/thread_page.rs`, `store/coverage_queries.rs`,
   `store/thread_queries.rs`. Not wired into sync yet.
2. ~~5d + 5e, with integration tests against Fastmail.~~ Code done
   2026-12-06: `threads.rs` (`threads_page`, `load_conversation`,
   `cached_conversation`), `sync::sync_email_changes` (account-wide delta, no
   head sync; `cannotCalculateChanges` → `reset_coverage`, which also drops the
   `Email` state so the next head page re-seeds it), `tests/threads_paging.rs`.
   The integration tests first ran 2026-12-07 and pass (`just test-integration`
   reads credentials from the environment or 1Password).
3. ~~5g across FFI + COSMIC + TUI + macOS in one commit. Remove `thread_depth`.~~
   Done 2026-12-06. Every frontend lists `ThreadSummary` rows (50 per page,
   `THREAD_PAGE_SIZE`), refreshes with `sync_email_changes` + `threads_page`,
   and opens rows with `cached_conversation` then `load_conversation`.
   Row actions go through `threads::set_thread_flag` / `threads::move_thread`
   (one batched `Email/set`; star marks the newest email, unstar clears
   all). The FFI takes `(mailbox_id, thread_id)` and rereads the row from
   the cache (`load_thread_row`), so Swift never holds stale per-email flags.
   Removed: `sync_emails*`, `prune_mailbox`, `save_messages_and_set_state`,
   `load_messages`, `load_thread(csv)`, the TUI's `threading.rs`, and COSMIC's
   collapse state. The `thread_depth` column stays in the schema, unused.
   The macOS list keeps `MessageInfo` as its row type, carrying thread counts.
4. ~~5f: rebase backfill onto `before` paging, add the config flag, remove
   `backfill_progress`.~~ Done 2026-12-07. `config::HistorySync`
   (`"history_sync": {"mode": "on", "max_per_mailbox": N}`, absent = off)
   replaces `max_messages_per_mailbox`, which is no longer read.
   `backfill_batch` fetches the next `OlderThan` page below the coverage
   mark (stepping past a stalled second like `threads_page`) and returns
   `Extended` or `Done`; the cap counts cached emails in the mailbox
   (`count_mailbox_emails`). `backfill::sync_history` walks the mailboxes
   one at a time in `backfill_order` (Inbox, Sent, the rest); TUI and COSMIC
   run it, macOS loops over `backfill_batch` through the FFI
   (`history_sync_folders` is empty unless the account opts in). The
   `backfill_progress` table is dropped. The per-folder progress text and
   COSMIC's "Sync full history" button are removed (no progress chrome in
   the MVP). The TUI now pauses only the account it is refreshing, and a
   COSMIC account edit keeps its `history_sync`.
5. ~~Update `cache.md` (tables, sync interaction, invariants) to match.~~
   Done: coverage, thread lists, conversations, history sync and the
   invariants they keep are documented; removing a folder or account now
   also removes its coverage rows.

### Tests required

- Keyset paging: stable across inserts at the head, no duplicate or missing
  threads, no thread split across pages.
- `before` paging: messages moved out of the mailbox between pages leave no
  gap (the regression for problem 4).
- A reply to the boundary thread between pages doesn't break the next page.
- `NeedsFetch` → fetch → coverage extended → `End` once the server is
  exhausted.
- Delta sync inside coverage: a new reply in an old thread moves the thread
  to the top; moving every email of a thread out removes the row.
- `cannotCalculateChanges` clears coverage and the view recovers.
- Conversation includes Sent replies that aren't in the viewed mailbox, and
  excludes Trash.
- Thread aggregates: unread is mailbox-scoped, count is whole-conversation.

### Deferred (after MVP)

Delta sync fetching the whole thread for a newly created email, so a reply to
a thread whose older emails aren't cached shows the right count before you open
it. Opening the conversation fixes the count today.
Reply tree / `thread_depth`, unthreaded mode per folder, backfill progress UI,
materialized thread table, `Email/queryChanges`, prefetching bodies for the
top N threads.

---

## Environment Variables for Integration Tests

```bash
# Required for any integration test
NEVERLIGHT_MAIL_JMAP_TOKEN=fmu1-...    # Fastmail API token
NEVERLIGHT_MAIL_USER=user@fastmail.com  # Account email

# Optional gates
NEVERLIGHT_MAIL_TEST_SEND=true          # Enable send tests (creates real emails)
NEVERLIGHT_MAIL_TEST_RECIPIENT=...      # a_sent_draft_moves_to_sent_and_arrives: where to send
NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN=.. # optional: sign in as the recipient to confirm delivery
```

Source from `.envrc` at repo root.
