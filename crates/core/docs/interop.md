# Server Interoperability

The core targets Fastmail, but nothing in it should depend on one server's
reading of RFC 8620 / 8621. The integration suites (`crates/core/tests/`)
run against every server below. CI runs the ones marked CI in the Interop
workflow (`.github/workflows/interop.yml`) on every push and PR to main and
weekly; `just test-interop` runs the same locally.

## Matrix

| Suite | Stalwart | Cyrus | Apache James |
|---|---|---|---|
| `mailbox_query_body` | ✅ | ✅ | ✅ |
| `flags_move_delete` | ✅ | ✅ | ❌ (1) |
| `sync_push_search` | ✅ | ✅ | ✅ |
| `threads_paging` | ✅ | ✅ | ✅ |
| `send_identity` | ✅ | ✅ | not run |
| `drafts_sync` (real send) | ✅ | ✅ | not run |
| `oauth_signin` | ✅ | n/a (2) | n/a (2) |

1. `updating_a_missing_email_is_not_found`: James answers an unknown id with
   `invalidArguments` ("Invalid UUID string"), not `notFound` (#41).
2. Password (HTTP Basic) only; no OAuth.

Fastmail, the production target, isn't in the matrix: `just test-integration`
runs the same suites against a real account, by hand and with its owner's
go-ahead, never on a schedule.

| | Stalwart | Cyrus | Apache James |
|---|---|---|---|
| Version | 1.2.4 (digest-pinned) | `cyrus-docker-test-server` (digest-pinned) | 3.9.1 `distributed` |
| Run with | `just test-stalwart` | `just test-cyrus` | by hand ([README](../tests/interop/james/README.md)) |
| In CI | yes | yes | no |
| Transport | HTTPS, per-run test CA | HTTP | HTTP |
| Footprint | 1 container | 1 container (amd64 + arm64) | 6 services |

## How the servers differ

What each server does that another doesn't, and what the core does about
it. A row here is a behaviour the core must keep handling; the suites are
what catch a regression.

| Behaviour | Stalwart | Cyrus | James | Core |
|---|---|---|---|---|
| Parsed To/Cc with an entry that isn't an address yet (`jo`) | kept; raw header has `<jo>` | dropped; raw header keeps `jo` | | Draft resume rebuilds To/Cc from `header:To:asRaw` / `header:Cc:asRaw` (`drafts::sync::draft_recipients`) |
| Identities | one per address | default-domain user: one identity, `email` empty, can't be changed | | Sending falls back to an address-less identity (`submit::identity_for_sending`); "which addresses are mine" still needs a match |
| `Email/query` `total` with `calculateTotal` | present | present | omitted | `QueryResult.total` is `Option<u32>`: missing is unknown, not zero |
| Unknown id in `Email/set` | `notFound` | `notFound` | `invalidArguments` | Classified as the server said (`SetErrorKind`); not papered over (#41) |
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
  container each and run on every push. James found real issues but is six
  services and close to unmaintained, so it stays a hand-run check.

## Adding a server

1. A compose file under `crates/core/tests/<server>/`, image pinned by digest.
2. `just <server>-up` / `<server>-down`: start empty, create alice and bob,
   seed alice's inbox from `tests/stalwart/seed.json`.
3. `just test-<server>`: the suites the server can run, as alice, sending to
   bob, one test at a time; the server removed afterwards.
4. Add it to `test-interop` and the Interop workflow's matrix, and a column
   here.
