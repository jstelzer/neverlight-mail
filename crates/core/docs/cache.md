# Cache Layer Design

## Purpose

The cache is a SQLite database holding a local replica of server state, so
the UI renders from disk while sync runs in the background. It is **not** an
offline mail store: it is a read-through cache with optimistic write-ahead
for flag changes. For each mailbox it records how far down it is complete
(coverage), so paging knows when to ask the server.

## Architecture

```
┌──────────────┐    CacheCmd (mpsc)    ┌─────────────────┐
│  async code  │ ──────────────────►   │  background     │
│  (tokio)     │                       │  thread         │
│              │ ◄──────────────────   │  (rusqlite)     │
│              │  Result (oneshot)     │                 │
└──────────────┘                       └─────────────────┘
```

`CacheHandle` is the only public type. It is `Clone + Send + Sync`. All
SQLite access happens on one dedicated thread, which sidesteps
`rusqlite::Connection`'s Send/Sync limits. Each command carries a
`oneshot::Sender` for its reply. The channel is unbounded: write volume is
bounded by sync frequency and user actions.

The database opens with `journal_mode=WAL` and `busy_timeout=5000`.

### One thread, measured (#18)

Every command for every account runs in arrival order on that one thread:
interactive work, sync, history sync and search share one queue. Each
command is timed from when it was sent: queued time and running time are
logged at debug (`cache: LoadThreads queued 2ms, ran 31ms`), and a warning
when the two add up to 250 ms or more.

`store/dispatch_tests.rs` measures it (`cargo test --release -p
neverlight-mail-core --lib cache_latency -- --ignored --nocapture`): a cache
file with one mailbox of 50,000 messages (10,000 with a 4 KB body), then
200,000, and an interactive loop (open the folder, load a page from halfway
down the list, toggle a flag, open a conversation and a body) while history
sync saves pages and searches run, each back to back. On an M-series Mac
(2026-12-12), release build, idle p50 at 50,000 / 200,000, and p50 / p95
with history sync and search both running at 200,000:

| interactive command | idle, 50k / 200k | loaded p50 / p95, 200k |
|---|---|---|
| open folder (first page) | 0.28 / 0.41 ms | 20 / 29 ms |
| load more (halfway down) | 0.24 / 0.31 ms | 20 / 25 ms |
| toggle flag | 0.19 / 0.19 ms | 19 / 24 ms |
| open conversation | 0.05 / 0.05 ms | 19 / 25 ms |
| open body | 0.02 / 0.01 ms | 19 / 25 ms |

Idle, nothing grows with the mailbox. Loaded, every command waits about the
same: behind the search ahead of it (about 3 ms at 50,000 messages, 11 ms at
200,000, 50 ms at most), which is the one cost that still grows, with the
full-text index. A history sync page (100 messages) saves in 3 to 10 ms. One
queue stays: no priority lane, no connection pool, no bounded channel.

Before #142, opening a folder grouped every email in the mailbox into
threads (32 ms idle at 50,000), and finding a page's emails scanned the
account; `mailbox_threads` and two indexed lookups replaced both.

## Tables

### `folders`

Mailbox metadata, keyed by `(account_id, path)` with a unique
`(account_id, mailbox_id)`. `parent_id` holds the parent mailbox's ID (NULL
at the top level); `load_folders` returns the same tree order as a live
fetch (`mailbox::sort_folders`: roles first, children after their parent). A full folder save upserts every folder and
removes the ones the server no longer has; a delta (`Mailbox/changes`)
upserts created/updated folders and removes destroyed ones. Removing a
folder removes its membership rows, its coverage, and any email left in no
mailbox (with its attachments).

### `messages`

Email summaries, keyed by `(account_id, email_id)`. Mailbox membership lives
in `message_mailboxes`, not here (the legacy `mailbox_id` column, with its
foreign key to `folders`, was dropped in step 6, #21). Every cached email
has membership: one placed in no mailbox isn't saved, and `reset_coverage`
drops the emails with their membership (#274).

Where an email is shown is the view's, not the cache's (#21): a thread row
carries the mailbox it was listed for (`ThreadSummary.mailbox_id`), which
its actions move from and check rights against; a lone email (a
conversation, a search hit) shows in the viewed mailbox if it's in it, else
in its own first mailbox (`MessageSummary::shown_in`).

**Address columns**: `sender` (the first From), `recipient` (the To list),
`cc` and `reply_to`, as `", "`-joined display forms that
`address::parse_address_list` reads back. Reply and reply-all build their
recipients from them (`reply::recipients`). Rows saved before migration 3
hold only the first To and no Cc or Reply-To until the server sends them
again.

**Body columns**: `body_rendered` (plain text) and `body_markdown` start NULL
and are filled when a body is first fetched. `load_body` returns `None` for
an email never opened; the caller fetches from the server and calls
`save_body`. Re-saving a summary keeps a cached body.
The columns hold html-safe-md's output, so when the converter changes,
append a migration step in `schema.rs` that calls `invalidate_bodies`: the
next start drops cached bodies once, and each is re-fetched and re-rendered
when next opened.

### Migrations

`schema::STEPS` lists every change to the schema, oldest first, and
`PRAGMA user_version` counts the steps applied. Each runs once, in order, in
its own transaction, and a failure is returned (`CacheError::Migration`)
instead of logged. Step 1 (`baseline`) brings a fresh or pre-versioning cache
to the old schema, using the old marker tables to skip what was done, then
drops them. Only ever append a step.

Each step takes the write lock (`BEGIN IMMEDIATE`) before it reads the
version, so connections opening the same file at once (another handle,
another process) apply it once: the second waits, then finds it done (#197).
The switch to WAL retries on `SQLITE_BUSY`, which SQLite returns for that
lock without waiting. Every step is also idempotent, as a backstop: run
again, it finds its work done (it checks for the first thing it makes; a
step commits whole) and changes nothing. `every_step_can_run_twice` holds
each new step to that.

Foreign keys are off while the steps run, so a step can rebuild a table
(create the new one, copy, drop the old, rename) without the drop cascading
to the rows that reference it; each step must pass `foreign_key_check`
before it commits. Step 6 rebuilt `messages` that way, keeping rowids so
`message_fts` still matches.

When a step can never be applied to the file (`CacheError::cache_cannot_migrate`:
its schema isn't what the step expects, or the file is damaged),
`CacheHandle::open` renames it to `cache-<app>.db.broken-<unix time>` and
starts an empty cache: everything in it can be fetched again. A transient
failure (a full disk, I/O, a lock held too long) rolls the step back and
leaves the file intact, so the open fails and the next one tries again.

A cache from a newer app (`CacheError::NewerSchema`) is left alone: that app
may be running, and would keep writing to a moved file. This run caches in
memory until it restarts, with the drafts database attached as usual.

### Drafts (#10)

Drafts can't be fetched again, so they live in their own file,
`drafts-<app>.db`, attached to the cache connection as `drafts` (the cache
thread serves both). It has its own migrations (`schema::DRAFT_STEPS`,
`PRAGMA drafts.user_version`) and is never moved aside: a failed drafts
migration fails `CacheHandle::open`.

- `drafts.draft`: one row per draft (local UUID `draft_id`), content as
  typed, `server_email_id` and `synced_at` for the server copy, and
  `updated_at` (ms; only moves forward, so an edit is always newer than the
  last sync). A draft stays with the account it was started in.
- `drafts.draft_attachment`: bytes per attachment, cascading with the draft,
  at most `drafts::MAX_ATTACHMENT_BYTES` per draft; replaced whole by
  `set_draft_attachments`, so typing doesn't rewrite them.
- `DraftSync` is derived: `LocalOnly` (no server copy), `Behind` (edited
  since), `Synced` (`synced_at >= updated_at`).
- Removing an account removes its drafts.

**Server copies** (`crate::drafts::push`, bookkeeping in
`store/draft_sync.rs`): a push creates the new copy in Drafts (`$draft`,
`$seen`) and destroys the last one in one `Email/set`, then records the new
copy's email ID with `synced_at` = the `updated_at` it pushed, so an edit
during the push leaves the draft `Behind`. Attachments are uploaded once;
after each push the new copy's attachment blob IDs are recorded (they last
as long as that copy), guarded by `attachments_at` so a push never records
blobs for attachments replaced meanwhile. A `blobNotFound` refusal forgets
them, and the next push uploads again. `import` fetches a server draft
(content, attachments and their blobs) as a synced local draft; importing
the same server copy twice resumes the same draft. Recipients go up as
typed: entries that don't parse yet are kept (`parse_unfinished_address_list`).

**Outbox** (#11, `drafts/outbox.rs`, queries in `store/outbox.rs`): every
send is queued, then drained. Drafts step 4 adds the send state to
`drafts.draft`: `send_state` NULL (a draft), `queued` (due at
`send_next_at`), `sending` (claimed at `send_claimed_at`) or `failed`
(`send_error`), with `queued_at` and `send_attempts`. A drain claims each due
message with one `UPDATE … WHERE send_state = 'queued'`, so two apps sharing
the drafts file never both send it; a claim older than
`outbox::CLAIM_EXPIRES_MS` is taken to be from an app that died mid-send.
`send_claimed_at` is the claim's token (#258): a send renews it just before
submitting (`UPDATE … WHERE send_claimed_at = <its token>`), so a send still
alive past the expiry (a slow upload, an app suspended mid-send) finds the
claim taken over and doesn't submit, and requeue and fail match the token,
so its outcome can't overwrite the drain that took over. A send can still
stall after renewing (an iPhone suspended there): the claim then expires,
another drain checks the server, finds nothing submitted and sends, and the
stalled submission lands too. So, just before renewing, a send reads the
copy's submissions with the server's `EmailSubmission` state, and submits
with that state as `ifInState` (#266): of two racing submissions, the one
that lands second is refused (`stateMismatch`), requeued, and found sent by
the next drain. A submission from elsewhere on the account in between
refuses it too, for a retry after the backoff. `crates/core/tla/Outbox.tla`
models this; with a drain free to stall or die anywhere, the message is sent
at most once.
Before sending a message with a server copy, the drain checks that copy: if
it has left Drafts or lost `$draft`, it was sent, and the local draft is just
deleted. Still a draft, its submissions decide (#155): one `pending` or
`final` is a send; only `canceled` ones (another app canceled it, #240) fail
the message, with their IDs kept in `canceled_seen` (drafts step 6), so a
retry sends it and only a new cancellation is reported again. A failure the connection explains is requeued with
`outbox::backoff` and stops the drain; a permanent one is `failed` until
retried. Unqueueing (to edit) makes it a plain draft again, except while
it's being sent.

**Send and discard** (`drafts/send.rs`): `send` refuses unfinished
recipients before touching the server (`SendError::Recipients`,
`NoRecipients`), sets the sender to the identity, pushes (the copy pushed is
what goes out), submits that email and moves it from Drafts to Sent
(`onSuccessUpdateEmail`), then deletes the local draft, keeping the server
copy, which is now the sent message. A failed send keeps the draft.
`discard` deletes the local draft first, then destroys its server copy; if
that fails (offline), `Discarded::ServerCopyLeft` says so and the copy stays
in Drafts, where it can be deleted like any message.

### `message_mailboxes`

Membership: `(account_id, email_id, mailbox_id)`, foreign key to `messages`
with `ON DELETE CASCADE`. Every save of an email replaces its rows with the
email's full `mailbox_ids`, so a move shows up as soon as the moved email is
re-fetched (delta sync, a page, or a conversation load). Each row also
carries a copy of its email's thread key and time (`thread_key`,
`received_at`), kept by triggers, for `mailbox_threads`.

### `mailbox_threads` (#142)

Each mailbox's thread list, materialized: one row per `(account_id,
mailbox_id, thread_key)` with `latest_ts`, the newest time among the
thread's emails in that mailbox. A thread-list page is a range scan of its
index `(account_id, mailbox_id, latest_ts DESC, thread_key)`, the same cost
at any mailbox size and any depth. Triggers (`store/thread_index.rs`) keep it:
a `message_mailboxes` row that's inserted, updated or deleted (directly or
by cascade) recomputes its thread in its mailbox, from that thread's rows
only; a change to an email's `thread_id` or `timestamp` rewrites its
membership rows' copies, which recomputes both threads. No write path
updates it by hand, so none can forget to.

### `mailbox_coverage`

How far down each mailbox the cache is complete, keyed by
`(account_id, mailbox_id)`:

| Column | Meaning |
|---|---|
| `oldest_email_id`, `oldest_received_at` | The coverage mark: the oldest email of the last page fetched. Both NULL only for a mailbox the server reported empty. |
| `reached_end` | 1 when the server has nothing older than the mark. |

No row means **uncovered**: the cache vouches for nothing in that mailbox,
whatever rows it happens to hold.

### `attachments`

Attachment bytes, keyed by `(account_id, email_id, idx)`, foreign key to
`messages` with `ON DELETE CASCADE`. Saved with the body.

### `sync_state`

JMAP state tokens per `(account_id, resource)`: `"Mailbox"`, and `"Email"`
(account-wide, RFC 8620 §5.2). Without an `Email` state there is nothing to
catch up on: the first thread page fetched seeds it.

### `masked_emails` (#177)

Each account's Fastmail masked addresses, keyed by `(account_id, id)`, so a
message can name the site its recipient address was made for without asking
the server. Masked Email has no `/changes`, so the frontend fetches the whole
list and `save_masked_emails` replaces the account's rows in one transaction.
Removing the account removes them. In the cache, not the drafts database:
it's the server's to rebuild.

### `message_fts`

FTS5 over `(subject, sender, recipient, cc, body_rendered)` (#222 step 2,
`store/search_index.rs`), kept in step with `messages` by triggers. A body is
indexed once it's been fetched. The tokenizer folds accents
(`unicode61 remove_diacritics 2`: "resume" finds "résumé"). There are no
prefix indexes: they cost more than they save (`search_index.rs`). `do_search` filters by `account_id` and orders by
the caller's `SearchOrder`: newest first (the default), oldest first, or
relevance, which ranks by `bm25()` with the subject weighted most, then the
sender, the recipients and the body, the newer first among equals (a search
with no text, only `is:`, `in:` or dates, has nothing to rank and comes
newest first). bm25 normalizes by the whole row's length, so of two equally
good matches the shorter message comes first. Only the cache can rank: JMAP
sorts by properties, not relevance.

"Did you mean" (#222 step 5, `search_suggest.rs`) reads the index's words
through `fts5vocab` (a temp table on the cache's connection; nothing is
added to the file). A word typed bare that no indexed word starts with is
folded by a temp FTS5 table with the same tokenizer, then compared with the
indexed words sharing its first letter (2-3 ms at 135,000 words), else with
all of them (57 ms). The closest by Damerau-Levenshtein wins (1 edit for 3
to 5 characters, 2 beyond), then the one in most messages. The suggestion is
the whole search with those words replaced, and it's offered only if it
finds something in the account. The vocabulary spans every account, so
that check is what keeps another account's words out.

## Coverage

**Invariant**: for a covered mailbox, the cache holds every thread that has
an email in it received at or after `oldest_received_at`.

How each path keeps it:

- **Head page** (uncovered mailbox): fetch the newest page of threads
  (`Email/query` with `collapseThreads`, then every email of those threads),
  save it, and set the mark to the page's oldest email.
- **Older page**: fetch with `before: mark + 1s`, save, and move the mark down
  to the page's oldest email. It never moves up. The extra second re-fetches
  the boundary second (an idempotent upsert), so a run of equal timestamps
  split by a page isn't skipped. If a full page shares one second, the mark
  can't move; the next fetch asks strictly before that second.
- **Delta sync** keeps the covered range current: new mail lands above the
  mark, moves and deletions apply inside it. A new email's thread comes with
  it (#13): one `Thread/get` for the threads of the created emails, then
  `Email/get` for those of their emails the cache doesn't hold, saved in the
  same batch. Older ones below the mark only count toward the thread's row
  (as a conversation load's do); they don't list on their own.
- **Listing below the mark**: while the server has more (`reached_end = 0`),
  `load_threads` lists nothing older than the mark, even rows the cache has
  (an old email moved in from another mailbox). A later page then never has
  to insert rows above ones already shown.
- **`cannotCalculateChanges`**: `reset_coverage` drops the account's cached
  emails (with bodies and attachments), every coverage and membership row,
  and the `Email` state, in one transaction. Each mailbox re-fetches its head
  on its next page, as for a new account, and a body is fetched again when
  its email is opened. Emails kept would be claimed by the state the next
  page seeds, refetched or not: one changed or deleted on the server
  meanwhile would stay stale for good, a deleted one in search (#274).

Page saves (`save_thread_page`) are atomic: the emails, their membership in
every mailbox they're in, the new coverage, and, only if none is stored, the
`Email` state. An existing state is never replaced by a page's, which may be
older; re-delivered changes are harmless upserts.

## Thread lists

`load_threads(account, mailbox, after, limit)` returns one row per thread
(`ThreadSummary`), grouped by `thread_id` (an email without one is its own
thread, keyed by `email_id`):

- Sorted by the thread's newest email **in this mailbox** (`latest_ts`
  DESC), ties by `thread_id` ASC: read from `mailbox_threads`, a page at a
  time.
- **Keyset paging**: a page continues strictly after its cursor
  `(latest_ts, thread_id)`. New mail at the head never shifts later pages,
  and no thread splits across pages. A thread that gets new mail jumps above
  the cursor; frontends dedupe by `thread_id` when applying a page.
- **Aggregates**: `message_count`, `has_attachments` and `participants`
  (distinct senders, newest first, capped) cover the whole conversation,
  leaving out Trash and Junk unless the viewed mailbox is one of them.
  `unread_count`, `is_starred` and `mailbox_emails` cover only the emails in
  this mailbox.
- **Page end** (`CachedPageEnd`): `More(cursor)` for a full page, `NeedsFetch`
  when the cache ran short and the server may have more (uncovered, or
  covered without `reached_end`), `End` otherwise. `threads::threads_page`
  answers `NeedsFetch` by fetching the next page and reading again.

`load_thread_row` returns one thread's row in a mailbox, keyed like a list
row, or `None` when none of its cached emails is in the mailbox.

## Conversations

`load_conversation(account, thread, viewed_mailbox)` returns a thread's
cached emails, oldest first, across mailboxes, without Trash and Junk unless
the viewed mailbox is one of them. `save_conversation` saves a thread as the
server reports it (`Thread/get` + `Email/get`) and removes cached emails of
the thread the server no longer has.

## Dual-Truth Flag Model

Flag changes show before the server confirms them. Three columns per email:

| Column | What it holds |
|---|---|
| `flags_server` | Last known server state (bit 0 = seen, bit 1 = flagged) |
| `flags_local` | What the UI shows |
| `pending_op` | Non-NULL while a change is in flight; `pending_op_at` records when |

```
┌─────────────┐
│ Idle        │  flags_server == flags_local, pending_op IS NULL
└─────┬───────┘
      │ update_flags (optimistic)
      ▼
┌─────────────┐
│ Pending     │  flags_local != flags_server, pending_op IS NOT NULL
└─────┬───┬───┘
      │   │ Server rejects → revert_pending_op: flags_local := flags_server
      │   └────────────────────────────────────────────► Idle
      │ Server confirms → clear_pending_op(new flags, base):
      │   Email state still base → both := new flags
      │   else                   → flags_local := flags_server
      └────────────────────────────────────────────────► Idle
```

A pending op older than 300 seconds is reverted at the start of each
`sync_email_changes` (`expire_pending_ops`), so a crash mid-change doesn't
leave a flag stuck.

**Sync during a pending op**: saving an email with a pending op updates its
server fields and `flags_server`, and keeps `flags_local`, `is_read`,
`is_starred` and the op. A background sync never clobbers an optimistic
change, and the change always settles to what the server last said
(#294, `tla/Flags.tla`): that save moves the Email state past these flags,
so no later sync brings them again. So revert and expiry go back to
`flags_server` as the sync left it, and a confirmation writes its own
flags (a guess: the row's flags when the change started) only if the
Email state is still `base`, the one `set_thread_flag` read before the
change (`state_base::check`); after a sync it settles to `flags_server`.
Each client runs one flag change per account at a time and never abandons
one mid-request (an abandoned one could land after the next).

**`is_read` / `is_starred`** duplicate the effective flags so queries need no
bit arithmetic. Invariant: `is_read == (effective & 1 != 0)` and
`is_starred == (effective & 2 != 0)`, where effective is `flags_local` while
an op is pending, else `flags_server`.

## Sync ↔ Cache

### Email changes (`sync::sync_email_changes`)

Account-wide; no mailbox focus and no head fetch.

1. Expire old pending ops.
2. No `Email` state: return `NotStarted` (the first page seeds it).
3. `Email/changes` since the state. Created and updated IDs are re-fetched
   with `Email/get`; emails in no mailbox are dropped.
4. `delta_email_batch` atomically removes destroyed emails (with membership
   and attachments), saves the fetched ones (replacing their membership),
   and stores the new state, only if the stored state is still the batch's
   `sinceState` (#269); otherwise another sync got there first, nothing is
   written, and the loop carries on from the stored state. An interrupted
   run resumes from the last saved batch.
5. Loop while `hasMoreChanges` (at most 50 rounds).

**Moves** (#305, `tla/Moves.tla`): a move the server confirmed removes the
emails from the cache, and the next sync brings them back in their new
folder. That removal is checked too: only if the `Email` state is still the
one read before the move. A sync since may have saved the email in its new
folder and moved the state past the move, and a row removed after that never
came back. `move_thread` then reads the thread again instead.
6. `cannotCalculateChanges`: `reset_coverage` (see Coverage), return `Reset`.

A frontend refresh is `sync_email_changes`, then the first page.

### Mailbox changes (`sync::sync_mailboxes`)

`Mailbox/changes` since the `Mailbox` state. Nothing changed: only the state
moves. Anything changed: a full `Mailbox/get` and a full folder save with the
delta's `newState` (#271): paths are built from every mailbox's parents, so a
renamed parent's subfolders change path though only the parent is reported,
and destroyed folders are pruned (with membership, coverage and orphaned
emails). The listing may be newer than `newState`; the cache is then ahead and
the next sync brings the rest. No state, or `cannotCalculateChanges`: the same
full fetch and save, with the `Mailbox/get` state. Each write lands only if
the `Mailbox` state is still the one the sync started from (invariant 13).

### History sync (`backfill`, opt-in)

Off unless the account's config sets `history_sync`. Each batch is an older
page below the coverage mark, the same fetch `threads_page` makes, so moves
and deletions between batches leave no gaps and there is no position state:
coverage is the progress. A mailbox is done when coverage reaches its end,
or when the cache holds `max_per_mailbox` of its emails
(`count_mailbox_emails`). Mailboxes go Inbox, Sent, then the rest.

## Invariants

1. **Account isolation**: every query and mutation filters by `account_id`.
   Removing an account removes all its rows, coverage and the thread index
   included, and refuses any written for it later by any process sharing the
   files (#259, #306, `tla/Removal.tla`): a sync or composer still running
   for it would write them back. Each file has a `removed_accounts` table,
   and triggers in the file that abort the insert with
   `CacheError::AccountRemoved`, so a refused batch rolls back whole and its
   state token stays unset. One mark for both files isn't enough: SQLite
   commits them one after the other. A migration that rebuilds an account
   table must make its trigger again (a test checks).
   Account IDs are new UUIDs, so an account added again never meets the
   refusal. `ACCOUNT_TABLES` (`store/accounts.rs`) lists the tables; a test
   fails if a table with an `account_id` column is missing from it.
2. **Coverage**: a covered mailbox holds every thread with an email in it at
   or after the mark; the mark only moves down; nothing below it is listed
   while the server has more.
3. **Stable paging**: pages are keyset-ordered; every thread appears once
   across pages, and inserts at the head don't shift later pages.
4. **Membership**: an email's membership rows equal its last-saved
   `mailbox_ids`. Moving every email of a thread out of a mailbox removes
   the thread's row there.
5. **Reset recovery**: after `reset_coverage` every mailbox is uncovered, and
   the `Email` state and every cached email of the account are gone (#274).
6. **State seeding**: a page save sets the `Email` state only if none exists.
7. **Atomic deltas**: a delta batch's removals, saves and state are one
   transaction.
8. **Pending-op preservation**: a sync never overwrites `flags_local`,
   `is_read`/`is_starred` or the op on an email with a pending op.
9. **Body independence**: bodies are keyed by `(account_id, email_id)` and
   survive summary upserts.
10. **FTS consistency**: the index follows inserts, updates and deletes.
11. **Folder cascade**: removing a folder removes its membership and
    coverage, and emails left in no mailbox with their attachments; emails
    still in other mailboxes stay.
12. **Flag round-trip**: `flags_to_u8` / `flags_from_u8` are lossless over
    all four combinations.
13. **The state never vouches for a lost change** (#269, #271;
    `tla/Sync.tla`, `tla/Mailboxes.tla`): every cached email and folder is
    at least as new as it was at the stored `Email` / `Mailbox` state. Each
    write of server data lands only if its type's state is still the one
    its request was based on (`store/state_base.rs`, checked inside the
    writing transaction); a stale one writes nothing (`Saved::Stale`):
    `Email`: a delta batch, a thread page, a conversation; `Mailbox`: a
    folder listing and a delta's state alone. Otherwise an older answer
    landing after a newer one would put back older data under a newer
    state, and the next sync would start past the change. A stale page or
    conversation is fetched again; a stale email batch's sync carries on
    from the stored state; a stale folder sync returns the cache's folders,
    which the sync that got there first wrote.

## Known Simplifications

1. **No body eviction**: bodies and attachments stay once fetched. The
   database grows until emails are removed by sync.
2. **Blunt reset**: `cannotCalculateChanges` drops the account's cached
   emails, bodies included, with its coverage and membership. Rare, and
   correct: nothing kept could be vouched for (#274).

## Test coverage

| Invariant / behavior | Tests | File |
|---|---|---|
| Account isolation | `messages_bodies_flags_and_removal_are_isolated_per_account`, `folders_are_isolated_per_account`, `search_results_are_isolated_per_account`, `coverage_goes_with_its_mailbox_or_account` | `message_queries.rs`, `folder_queries.rs`, `search_queries.rs` |
| Coverage marks | `mailbox_starts_uncovered`, `head_page_sets_coverage`, `empty_head_page_is_covered_and_complete`, `older_page_extends_coverage_downward`, `older_page_never_moves_coverage_up`, `older_page_on_uncovered_mailbox_is_rejected` | `coverage_queries.rs` |
| Nothing listed below the mark | `nothing_below_coverage_mark_is_listed_while_server_has_more`, `uncovered_mailbox_needs_fetch_even_with_cached_rows`, `whole_mailbox_cached_lists_everything_and_ends`, `empty_covered_mailbox_ends` | `thread_queries.rs` |
| Fetch requests | `uncovered_mailbox_fetches_head`, `covered_mailbox_fetches_below_its_mark`, `progress_after_a_fetch_keeps_the_new_mark`, `stalled_boundary_steps_past_its_second` | `threads.rs` |
| Stable paging | `keyset_pages_cover_every_thread_once`, `new_mail_at_head_does_not_shift_next_page`, `equal_timestamps_order_by_thread_id_across_pages`, `threads_sort_by_newest_in_mailbox_email`, `reply_moves_thread_to_top` | `thread_queries.rs` |
| Thread aggregates | `thread_is_one_row_with_conversation_aggregates`, `trash_and_junk_do_not_count_unless_viewed`, `participants_are_distinct_and_capped`, `thread_row_matches_its_list_row_and_is_none_outside_the_mailbox` | `thread_queries.rs` |
| Membership | `page_save_records_membership_in_every_mailbox`, `message_in_multiple_mailboxes_loads_from_both`, `delta_sync_move_removes_junction_row`, `moving_every_email_out_removes_the_row` | `coverage_queries.rs`, `message_queries.rs`, `thread_queries.rs` |
| Conversations | `conversation_is_oldest_first_and_spans_mailboxes`, `saving_conversation_removes_emails_the_server_dropped`, `empty_server_thread_clears_the_conversation` | `thread_queries.rs` |
| Reset recovery | `reset_coverage_forgets_coverage_membership_state_and_messages` | `coverage_queries.rs` |
| State seeding | `page_save_seeds_but_never_replaces_email_state` | `coverage_queries.rs` |
| Atomic deltas | `delta_email_batch_removes_and_saves_atomically`, `delta_batch_saves_cross_mailbox_messages` | `message_queries.rs` |
| No lost change (#269, #271) | `a_conversation_fetched_before_a_change_doesnt_undo_it`, `a_page_fetched_before_a_change_doesnt_undo_it`, `a_sync_that_saw_less_doesnt_undo_one_that_saw_more`, `a_folder_listing_read_before_a_rename_doesnt_undo_it`, `an_email_deleted_while_changes_couldnt_be_calculated_isnt_kept` (#274) | `sync_race_tests.rs` |
| Moves racing a sync (#305) | `a_sync_that_saw_the_move_before_its_reply_keeps_the_email`, `a_sync_that_missed_the_move_doesnt_keep_it_in_the_old_folder`, `a_move_whose_reply_was_lost_shows_after_the_next_sync`, `a_sync_that_read_before_the_move_is_corrected_by_the_next` | `threads_move_tests.rs` |
| Subfolder paths (#271) | `a_renamed_parent_takes_its_subfolders_paths_with_it` | `sync_tests.rs` |
| Unknown membership (#21) | `an_email_with_unknown_membership_does_not_count` | `thread_queries/list_tests.rs` |
| No `messages.mailbox_id` (#21) | `dropping_messages_mailbox_id_keeps_the_mail`, `removing_an_emails_first_mailbox_keeps_it_in_the_others` | `schema_tests.rs`, `folder_queries_tests.rs` |
| A new email's thread (#13) | `a_reply_brings_the_rest_of_an_uncached_thread`; interop `a_reply_to_an_uncached_thread_counts_the_whole_thread` | `sync_tests.rs`, `tests/sync_push.rs` |
| Pending ops | `pending_op_preserved_during_sync_upsert`, `clear_pending_op_applies_server_flags`, `revert_pending_op_restores_server_flags`, `expire_pending_ops_reverts_old_ops`, `expire_pending_ops_preserves_fresh_ops`, `update_flags_sets_pending_op_at`, `clear_pending_op_clears_pending_op_at` | `message_queries.rs`, `flag_queries.rs` |
| Body independence | `upsert_preserves_cached_body` | `message_queries.rs` |
| Migrations | `a_fresh_cache_gets_every_step`, `a_failing_step_leaves_the_cache_at_the_step_before`, `a_cache_from_a_newer_app_is_refused` | `schema.rs` |
| FTS | `fts_triggers_work`, `fts_finds_updated_subject`, `fts_removes_deleted_message`, `search_prefix_matching`, `the_step_indexes_what_was_cached`, `accents_are_folded_both_ways`, `the_triggers_keep_every_column_current`, `a_subject_match_outranks_a_newer_body_match` | `schema.rs`, `search_index.rs`, `search_queries.rs` |
| Folder cascade | `folder_removal_cascades_to_messages_and_attachments`, `remove_folders_by_id_cascades`, `remove_folders_by_id_does_not_affect_others`, `upsert_folders_does_not_delete_unmentioned`, `save_folders_updates_existing_mailbox_when_path_changes` | `message_queries.rs`, `folder_queries.rs` |
| Folder order, state | `load_folders_sorts_inbox_first_then_by_sort_order_then_alpha`, `state_get_set_round_trip`, `an_unversioned_cache_keeps_its_data_and_loses_its_markers`, `bodies_from_an_older_render_are_dropped` | `folder_queries.rs`, `schema.rs` |
| Flag round-trip | `flag_encoding_round_trips_all_combinations` | `flag_queries.rs` |
| History sync order | `inbox_and_sent_go_first_and_the_rest_keep_their_order`, `only_a_mailbox_covered_to_its_end_is_finished` | `backfill.rs` |

Against Fastmail (`tests/threads_paging.rs`, `just test-integration`):
`pages_are_ordered_unique_and_match_the_server`,
`conversation_matches_thread_get`, `email_changes_start_after_first_page`,
`backfill_extends_coverage_until_its_cap`.
