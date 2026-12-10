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
| `flags_move_delete` | ✅ | ✅ | ❌ (1) | ✅ |
| `sync_push_search` | ✅ | ✅ | ✅ | ✅ |
| `threads_paging` | ✅ | ✅ | ✅ | ✅ |
| `send_identity` | ✅ | ✅ | not run | ✅ |
| `drafts_sync` (real send) | ✅ | ✅ | not run | ✅ (3) |
| `oauth_signin` | ✅ | n/a (2) | n/a (2) | discovery ✅, sign-in not run (4) |

1. `updating_a_missing_email_is_not_found`: James answers an unknown id with
   `invalidArguments` ("Invalid UUID string"), not `notFound` (#41).
2. Password (HTTP Basic) only; no OAuth.
3. `a_sent_draft_moves_to_sent_and_arrives` sends real mail, so it needs
   `NEVERLIGHT_MAIL_TEST_SEND=true` and a recipient and runs against Fastmail
   only when asked for. On 2026-12-10 it sent to the account owner's own
   address; the test confirmed the Sent copy, and the owner confirmed
   delivery (no recipient token, so the test didn't sign in to check).
4. Sign-in, refresh and denied consent drive Stalwart's own sign-in API;
   against Fastmail only discovering the authorization server runs.

Fastmail is the production target and a real account, so its column comes
from `just test-integration`, run by hand with the account owner's go-ahead
(last: 2026-12-10), never in CI. A test that skips reports `ok`; note 4 says
which ones skipped.

| | Stalwart | Cyrus | Apache James | Fastmail |
|---|---|---|---|---|
| Version | 1.2.4 (digest-pinned) | `cyrus-docker-test-server` (digest-pinned) | 3.9.1 `distributed` | production |
| Run with | `just test-stalwart` | `just test-cyrus` | by hand ([README](../tests/interop/james/README.md)) | `just test-integration` (a real account; by hand) |
| In CI | yes | yes | no | no |
| Transport | HTTPS, per-run test CA | HTTP | HTTP | HTTPS |
| Footprint | 1 container | 1 container (amd64 + arm64) | 6 services | n/a |

## How the servers differ

What each server does that another doesn't, and what the core does about
it. A row here is a behaviour the core must keep handling; the suites are
what catch a regression.

| Behaviour | Stalwart | Cyrus | James | Core |
|---|---|---|---|---|
| Parsed To/Cc with an entry that isn't an address yet (`jo`) | kept; raw header has `<jo>` | dropped; raw header keeps `jo` | | Draft resume rebuilds To/Cc from `header:To:asRaw` / `header:Cc:asRaw` (`drafts::sync::draft_recipients`) |
| Identities | one per address | default-domain user: one identity, `email` empty, can't be changed | | Sending falls back to an address-less identity (`submit::identity_for_sending`); "which addresses are mine" still needs a match |
| `Email/query` `total` with `calculateTotal` | present | present | omitted | `QueryResult.total` is `Option<u32>`: missing is unknown, not zero |
| Unknown id in `Email/set` | `notFound` | `notFound` (as Fastmail) | `invalidArguments` | Classified as the server said (`SetErrorKind`); not papered over (#41) |
| `canCalculateChanges` | | | `false` | Full resync on `cannotCalculateChanges` |
| `primaryAccounts` in the session | set | set | empty | Not read: the session takes the personal account with the mail capability |
| Back-reference resolving to a string where an array is expected | | rejected (`invalidArguments`), as Fastmail does | | References point at arrays |
| Concurrent changes to one message | `forbidden` ("Another process modified this message") | | | #24 |
| Session URL | `/jmap/session` | `/jmap/` via `/.well-known/jmap` (redirect) | `/jmap/session`; `url.prefix` must be set | Discovery follows `/.well-known/jmap` |

A blank cell means the behaviour wasn't seen or isn't known on that server.

## Lessons

- **One server hides client bugs.** Stalwart is lenient: it keeps unfinished
  addresses, gives every account a usable identity, always reports totals.
  Each of those was an assumption in the core until another server broke it.
- **Read raw data where the spec leaves interpretation to the server.**
  RFC 8621 lets the server decide how to parse a malformed address; the raw
  header is the same everywhere.
- **Treat what the spec allows as absent as absent:** totals, change
  tracking, primary accounts, an identity's address.
- **Tests must not keep state between runs.** A cache file kept between
  runs replayed one container's sync state into the next; it only showed
  against Cyrus, whose account id never changes.
- **What's cheap to run is what stays tested.** Stalwart and Cyrus are one
  container each and run on every push. James found real issues, but its
  JMAP needs six services, each with its own deployment trap (see its
  [README](../tests/interop/james/README.md)), so it stays a hand-run check.

## Adding a server

1. A compose file under `crates/core/tests/<server>/`, image pinned by digest.
2. `just <server>-up` / `<server>-down`: start empty, create alice and bob,
   seed alice's inbox from `tests/stalwart/seed.json`.
3. `just test-<server>`: the suites the server can run, as alice, sending to
   bob, one test at a time; the server removed afterwards.
4. Add it to `test-interop` and the Interop workflow's matrix, and a column
   here.
