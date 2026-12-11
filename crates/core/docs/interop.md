# Server Interoperability

The core targets Fastmail, but nothing in it should depend on one server's
reading of RFC 8620 / 8621. The integration suites (`crates/core/tests/`)
run against every server below. CI runs the ones marked CI in the Interop
workflow (`.github/workflows/interop.yml`) on every push and PR to main and
weekly; `just test-interop` runs the same locally.

## Matrix

| Suite | Stalwart | Cyrus | Apache James | Fastmail |
|---|---|---|---|---|
| `mailbox_query_body` | ✅ | ✅ | ✅ | ✅ |
| `flags_move_delete` | ✅ | ✅ | ✅ but 1 skipped (1) | ✅ |
| `sync_push_search` | ✅ | ✅ | ✅ | ✅ |
| `threads_paging` | ✅ | ✅ | ✅ | ✅ |
| `send_identity` | ✅ | ✅ | ✅ | ✅ |
| `drafts_sync` (real send) | ✅ | ✅ | ✅, delivery not checked (5) | ✅ (3) |
| `oauth_signin` | ✅ | n/a (2) | n/a (2) | discovery ✅, sign-in not run (4) |

1. `updating_a_missing_email_is_not_found` is skipped (`--skip` in
   `just test-james`): James answers an unknown id with `invalidArguments`
   ("For input string" on the memory build, "Invalid UUID string" on the
   distributed one), not `notFound` (#41).
2. Password (HTTP Basic) only; no OAuth.
3. `a_sent_draft_moves_to_sent_and_arrives` sends real mail, so it needs
   `NEVERLIGHT_MAIL_TEST_SEND=true` and a recipient and runs against Fastmail
   only when asked for. On 2026-12-10 it sent to the account owner's own
   address; the test confirmed the Sent copy, and the owner confirmed
   delivery (no recipient token, so the test didn't sign in to check).
4. Sign-in, refresh and denied consent drive Stalwart's own sign-in API;
   against Fastmail only discovering the authorization server runs.
5. The send and the Sent copy are checked; delivery to bob isn't (no
   recipient token). James does deliver, within a fraction of a second (its
   log shows it), but the test finds bob's copy with a subject filter, and
   the memory build's search doesn't match text after a `[`: the test's
   `[neverlight test] …` subject finds nothing (see below).

Fastmail is the production target and a real account, so its column comes
from `just test-integration`, run by hand with the account owner's go-ahead
(last: 2026-12-10), never in CI. A test that skips reports `ok`; notes 4
and 5 say which ones skipped.

| | Stalwart | Cyrus | Apache James | Fastmail |
|---|---|---|---|---|
| Version | 1.2.4 (digest-pinned) | `cyrus-docker-test-server` (digest-pinned) | 3.9.1 `memory` (digest-pinned) | production |
| Run with | `just test-stalwart` | `just test-cyrus` | `just test-james` | `just test-integration` (a real account; by hand) |
| In CI | yes | yes | yes | no |
| Transport | HTTPS, per-run test CA | HTTP | HTTP | HTTPS |
| Footprint | 1 container | 1 container (amd64 + arm64) | 1 container (amd64; emulated on Apple silicon) | n/a |

## How the servers differ

What each server does that another doesn't, and what the core does about
it. A row here is a behaviour the core must keep handling; the suites are
what catch a regression.

| Behaviour | Stalwart | Cyrus | James | Core |
|---|---|---|---|---|
| Parsed To/Cc with an entry that isn't an address yet (`jo`) | kept; raw header has `<jo>` | dropped; raw header keeps `jo` | | Draft resume rebuilds To/Cc from `header:To:asRaw` / `header:Cc:asRaw` (`drafts::sync::draft_recipients`) |
| Draft body line endings (`bodyValues`) | as sent (LF) | as sent (LF) | CRLF | Draft resume converts CRLF to LF (`drafts::sync::draft_body`) |
| Identities | one per address | default-domain user: one identity, `email` empty, can't be changed | | Sending falls back to an address-less identity (`submit::identity_for_sending`); "which addresses are mine" still needs a match |
| `Email/query` `total` with `calculateTotal` | present | present | omitted (seen on the distributed build) | `QueryResult.total` is `Option<u32>`: missing is unknown, not zero |
| Unknown id in `Email/set` | `notFound` | `notFound` (as Fastmail) | `invalidArguments` | Classified as the server said (`SetErrorKind`); not papered over (#41) |
| `subject` filter with text after `[` | matches | matches | memory build: no match | None; the James run doesn't check delivery by subject |
| `canCalculateChanges` | | | `false` | Full resync on `cannotCalculateChanges` |
| `primaryAccounts` in the session | set | set | set (memory); empty (distributed) | Read first (#101); else the personal account with the mail capability |
| A new user's mailboxes | | | created on the first `Mailbox/get`; a `Mailbox/query` before that finds none | None needed. The test seed (`_seed-alice`) finds the inbox with `Mailbox/get` |
| Back-reference resolving to a string where an array is expected | | rejected (`invalidArguments`), as Fastmail does | | References point at arrays |
| Concurrent changes to one message | `forbidden` ("Another process modified this message") | | | #24 |
| EventSource `closeafter` other than `state` / `no` (a count) | 400 | accepted | 400 | Sends `state` or `no` only (`push::CloseAfter`, #110); Fastmail accepted the count core sent before |
| A change pushed over EventSource | at once | on the next `jmap_pushpoll` (60 s on the test image; its `idled` can't bind its socket) | at once | None; `push_delivers_a_change_made_elsewhere` waits up to 90 s |
| Request limits (`maxObjectsInGet`/`Set`, `maxCallsInRequest`, `maxSizeRequest`, `maxConcurrentRequests`) | 500, 500, 16, 10 MB, 4 | 4096, 4096, 256, 50 MiB, 5 | 500, 500, 16, 10 MB, 4 | Kept to (#98) |
| Session URL | `/jmap/session` | `/jmap/` via `/.well-known/jmap` (redirect) | `/jmap/session`; `url.prefix` must be set | Discovery follows `/.well-known/jmap` |

A blank cell means the behaviour wasn't seen or isn't known on that server.

## Apache James: memory and distributed

James ships several distributions with the same JMAP code. CI runs `memory`:
one container, everything in memory, up in seconds. It differs from the
production `distributed` build where storage and search differ: numeric ids
instead of UUIDs, an in-memory search instead of OpenSearch (hence the
subject filter above), and a filled-in `primaryAccounts`.

The first James run (#30) used `distributed`: six services (Cassandra,
OpenSearch, RabbitMQ, S3, Tika and James), each with a deployment trap
(Cassandra 5 breaks startup, RabbitMQ needs its `guest` user, S3 needs a
fixed alias and keys). That POC and its notes are in git history
(`crates/core/tests/interop/james/`, last in 98093b8); `memory` replaced it.

## Lessons

- **One server hides client bugs.** Stalwart is lenient: it keeps unfinished
  addresses, gives every account a usable identity, always reports totals.
  Each of those was an assumption in the core until another server broke it.
- **Read raw data where the spec leaves interpretation to the server.**
  RFC 8621 lets the server decide how to parse a malformed address; the raw
  header is the same everywhere.
- **Treat what the spec allows as absent as absent:** totals, change
  tracking, primary accounts, an identity's address.
- **Normalize what the editors keep.** A body's line endings are the
  server's to choose; the core keeps LF and converts on the way in.
- **Tests must not keep state between runs.** A cache file kept between
  runs replayed one container's sync state into the next; it only showed
  against Cyrus, whose account id never changes.
- **What's cheap to run is what stays tested.** James stayed a hand-run
  check while it meant six services. Its one-container `memory` image runs
  the same JMAP, so it joined CI. Check a project's lighter distributions
  before ruling it out on cost.

## Adding a server

1. A compose file under `crates/core/tests/<server>/`, image pinned by digest.
2. `just <server>-up` / `<server>-down`: start empty, create alice and bob,
   seed alice's inbox from `tests/stalwart/seed.json`.
3. `just test-<server>`: the suites the server can run, as alice, sending to
   bob, one test at a time; the server removed afterwards.
4. Add it to `test-interop` and the Interop workflow's matrix, and a column
   here.
