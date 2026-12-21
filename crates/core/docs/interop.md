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
| `flags_move_delete` | ✅ | ✅ | ✅, 1 left out (1) | ✅, 1 left out (6) |
| `sync_push` | ✅ | ✅ | ✅ | ✅ |
| `search` | ✅ | ✅ | ✅, 3 left out (10) | ✅ |
| `threads_paging` | ✅ | ✅ | ✅ | ✅ |
| `send_identity` | ✅, 1 left out (8) | ✅, 2 left out (7, 8) | ✅, 1 left out (8) | ✅ |
| `drafts_sync` (real send) | ✅, 1 left out (5) | ✅ | ✅ | ✅ (3), 1 left out (5) |
| `outbox` (real send) | ✅ | ✅ | ✅ | ✅ |
| `rules_store` (#339) | ✅, 1 left out (11) | ✅ | ✅, 1 left out (12) | ✅ |
| `rules_run` (#339) | ✅ | ✅ | ✅ | not yet run |
| `oauth_signin` | ✅ | n/a (2) | n/a (2) | discovery ✅, sign-in by hand (4) |

1. `updating_a_missing_email_is_not_found` is left out (`just test-james`): James answers an unknown id with `invalidArguments`
   ("For input string" on the memory build, "Invalid UUID string" on the
   distributed one), not `notFound` (#41).
2. Password (HTTP Basic) only; no OAuth.
3. Against two test users on our own Fastmail account (#110):
   `alice@neverlight.com` runs the suites and sends to `bob@neverlight.com`,
   and the test signs in as bob to confirm delivery.
4. A column says what the suites check, not what the client supports.
   Sign-in, refresh, denied consent and a grant sealed for another host
   (#151) need someone at the server's sign-in page; against Stalwart the test plays that part through Stalwart's own
   sign-in API, and nothing can for Fastmail's page. So `just test-fastmail`
   checks discovery only, and Fastmail sign-in (the apps' OAuth, which
   macOS uses) is checked by hand.
5. `attachments_over_the_servers_limit_are_refused_before_upload`: the
   server's per-message limit (50 MB) is above the local 25 MB cap, so the
   refusal can't be the server's.
6. `a_mailbox_shared_read_only_refuses_changes`: Fastmail offers no JMAP
   mailbox sharing (it refuses both RFC 9670's capability and James's).
7. `the_vacation_response_is_saved_and_read_back` (#178): Cyrus's test
   image turns the vacation response off (`jmap_vacation: no`, which its
   config calls buggy). Core reads it as not offered there. Fastmail runs
   it: the test users' API tokens carry its scope.
8. `a_masked_address_is_changed_and_read_back` (#177): Masked Email is
   Fastmail's own (`https://www.fastmail.com/dev/maskedemail`), so only
   Fastmail runs it. It reuses one address of alice's (for
   `https://test.neverlight.com`), made by the first run.
9. `contacts_are_synced_and_suggested` (#179): James has no JMAP contacts
   (RFC 9610), so it's left out there. Stalwart, Cyrus and Fastmail run it.
10. `a_thread_is_one_hit` and `pages_follow_on_in_either_order`: the memory
   build ignores `collapseThreads`, so every matching email is a hit.
   `an_excluded_keyword_narrows_the_search`: its `notKeyword` stops
   excluding late in the full run (see "How the servers differ"; #222).
11. `rules_header_is_found`: Stalwart's `Email/query` doesn't match a header
   of our own with the `header` filter (no hits after a minute), though it
   keeps and returns the header (#339).
12. `rules_keyword_finds_only_its_messages`: the memory build's `hasKeyword`
   condition also finds messages without the keyword (a seed message,
   checked 2026-12-21), so the rules store checks each message's keywords
   itself (#339).

Fastmail is the production target, so its column comes from `just
test-fastmail`: the Fastmail workflow (`.github/workflows/fastmail.yml`) runs
it weekly, on demand, and on a PR that changes the workflow, with the two
users' API tokens as the secrets `NEVERLIGHT_MAIL_ALICE` and
`NEVERLIGHT_MAIL_BOB` (locally, from 1Password:
`op://Private/neverlight-mail-test-users/{alice,bob}_jmap_token`). Alice's
inbox holds the local servers' seed mail, put there once by `just
fastmail-seed` (the suites search it; Fastmail indexes new mail too slowly to
wait on). `just test-integration` runs the suites against any account by hand; don't point it
at one with mail you care about; it leaves the sending and Stalwart sign-in
tests ignored, and lists them so.

**Nothing skips quietly (#42).** A test that can't apply to a server panics
there, and that server's recipe leaves it out (`--skip`, with the reason in
a comment: notes 1, 4, 5, 6, 7 and 8). A missing credential, recipient or inbox mail
panics too. Each server recipe runs through
`crates/core/tests/run-server-suites.sh`, which ends with a line like
`Inventory: 32 passed of 32 expected; 0 ignored; skipped here: …` and fails
unless every test the suites hold, less that server's skips, ran and passed.
The suites need the `server-tests` feature, so a plain `cargo test` (`just
check`) doesn't build them.

| | Stalwart | Cyrus | Apache James | Fastmail |
|---|---|---|---|---|
| Version | 1.2.4 (digest-pinned) | `cyrus-docker-test-server` (digest-pinned) | 3.9.1 `memory` (digest-pinned) | production |
| Run with | `just test-stalwart` | `just test-cyrus` | `just test-james` | `just test-fastmail` (two test users) |
| In CI | yes | yes | yes | weekly (Fastmail workflow) |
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
| `subject` filter with text after `[` | matches | matches | memory build: no match | None. The delivery check lists the recipient's inbox instead of searching |
| `collapseThreads` in `Email/query` | one email per thread | one email per thread | memory build: ignored, every matching email is a hit | None (#222). Its thread and paging search cases are skipped there |
| `notKeyword` filter condition | applied | applied | memory build: applied on a fresh server, after any one suite and after another keyword changes, but after the full sequence of suites `subject:cabin -is:starred` finds the starred message (cause not found) | None (#222). `an_excluded_keyword_narrows_the_search` is skipped there |
| `SearchSnippet/get` | marks matches | marks matches | marks matches | A server refusing it is asked again without snippets (`email::search`) |
| A new message in full-text search | | | | Fastmail: from about a second to over 30 s; `search_by_text` waits up to 2 minutes |
| `canCalculateChanges` | | | `false` | Full resync on `cannotCalculateChanges` |
| `primaryAccounts` in the session | set | set | set (memory); empty (distributed) | Read first (#101); else the personal account with the mail capability |
| A new user's mailboxes | | | created on the first `Mailbox/get`; a `Mailbox/query` before that finds none | None needed. The test seed (`_seed-alice`) finds the inbox with `Mailbox/get` |
| Back-reference resolving to a string where an array is expected | | rejected (`invalidArguments`), as Fastmail does | | References point at arrays |
| A message storing data (#339, `rules_store`, checked 2026-12-20): an unsubscribed folder; a keyword of our own, read and queried (`hasKeyword`); a JSON attachment, downloaded byte for byte (UTF-8, CRLF and LF, trailing space); a header of our own, read (`header:X:asText`) and queried (`header` filter) | all kept; the `header` query finds nothing, a minute later too | all kept and found | all kept, if the attachment is given as `attachments`: one given in `bodyStructure` is dropped (the message is created without it); `hasKeyword` finds it, and messages without the keyword too (memory build, 2026-12-21) | The store (`rules/store.rs`) finds its message by keyword, not header, checks each one's keywords itself, and creates it as drafts do (`textBody` + `attachments`). Fastmail: all kept and found |
| Concurrent changes to one message | `forbidden` ("Another process modified this message") | | | #24 |
| EventSource `closeafter` other than `state` / `no` (a count) | 400 | accepted | 400 | Sends `state` or `no` only (`push::CloseAfter`, #110); Fastmail accepted the count core sent before |
| A change pushed over EventSource | at once | on the next `jmap_pushpoll` (60 s on the test image; its `idled` can't bind its socket) | at once | None; `push_delivers_a_change_made_elsewhere` waits up to 90 s |
| Request limits (`maxObjectsInGet`/`Set`, `maxCallsInRequest`, `maxSizeRequest`, `maxConcurrentRequests`) | 500, 500, 16, 10 MB, 4 | 4096, 4096, 256, 50 MiB, 5 | 500, 500, 16, 10 MB, 4 | Kept to (#98) |
| Sharing a mailbox (bob → alice, read-only) | `shareWith` (RFC 9670); in bob's account, a second account in alice's session; a flag change refused `forbidden` | as Stalwart | `sharedWith` (IMAP ACL letters, its own capability); in alice's account, listed only to a request using that capability; a flag change refused `notFound` | Core reads only the session's mail account and sends neither capability, so shared mailboxes don't show yet. `a_mailbox_shared_read_only_refuses_changes` reaches them itself and checks `myRights` is read-only and both core and the server refuse a change |
| One `Email/set` destroying every email of a thread of two or more | | | memory build: every later `Email/query` returns no ids (the emails are still there to `Email/get`); one email per call doesn't | None in core (it's James's bug). `a_reply_to_an_uncached_thread_counts_the_whole_thread` cleans up one email at a time |
| A refresh token after the token endpoint replaced it | still accepted | (passwords only) | (passwords only) | Fastmail's docs: reusing one revokes the authorization. So renewals of an account take turns across processes, and a refused token is discarded only if it's still the stored one (#174). Nothing relies on a replaced token's retirement: a grant handed to another host (#151) is protected by its encryption to a key that dies with the import |
| What an OAuth sign-in's scope reaches (#176) | lists `scope:mail`, `scope:contacts`, `scope:calendars` and its own; registers a client with any scope asked for, an unknown one too | (passwords only) | (passwords only) | Fastmail, checked 2026-12-12 with a browser sign-in: `scope:mail` gives mail, submission and vacation response; `scope:contacts` adds contacts, in a second personal account (follow `primaryAccounts` per capability); Masked Email needs `https://www.fastmail.com/dev/maskedemail` and `urn:ietf:params:jmap:core` together (alone, registration is refused, `invalid_client_metadata`), granted though its metadata doesn't list it. An API token reaches what its scopes ticked at creation say: the test users' (re-issued 2026-12-13 with Email, Email submission, Vacation response, Masked Email and Contacts) list every one of them on the mail account, and contacts on a second personal account too. Core requires `scope:mail` and asks for each shipped feature's scope as optional (`SIGN_IN_SCOPES`): Masked Email's with `jmap:core` (#177). The granted scope is kept with the account and asked for again on every renewal (#176) |
| Revoking a refresh token | | (passwords only) | (passwords only) | Fastmail: revoking it ends the grant, its access token too (a second revoke, of the access token, is a 400) |
| The vacation response (RFC 8621 §8, #178) | offered; saved and read back as sent | the test image turns it off (`jmap_vacation: no`, "buggy"), yet `primaryAccounts` still names an account for it | offered; saved and read back as sent | Offered only where an account lists the capability (`CapabilityAccounts`), never on `primaryAccounts` alone. Fastmail: a browser sign-in's session has it, and an API token's when created with its scope (#176). Cyrus skips the test |
| Masked Email (#177) | | | | `MaskedEmail/get` and `/set` under `https://www.fastmail.com/dev/maskedemail`, in the mail account (the test users' tokens, and a browser sign-in granted its scope with `jmap:core`, #176). Checked 2026-12-13 (`just test-fastmail`): `ids: null` lists the account's addresses; an update of `state` alone is accepted and reads back; a create returns at least `id` and `email`. Core offers it only where an account lists the capability, like the vacation response |
| Contacts (RFC 9610, #179) | `urn:ietf:params:jmap:contacts` on the mail account. Checked 2026-12-13: `ContactCard/set` with `addressBookIds`, a `name` of components and `emails`; `/query`, `/get` with `properties`, `/changes` as core uses them | as Stalwart | not offered | The test users' tokens list it on the mail account (the personal book, `isDefault`) and on a second account holding the organization's shared, read-only Global Address Book. Core syncs every account listing it (`CapabilityAccounts::contacts`, the primary first). A card's name may be components only (no `full`); core joins given names, then surnames |
| A new email in two mailboxes | created | created | refused (`invalidArguments`: "mailboxIds need to have size 1"); adding the second with an update works (checked 2026-12-20) | Core creates in one. The folder delete test (#331) adds the second after |
| `Email/set` create with a `bodyStructure` | builds the message from it | builds the message from it | ignores it: an empty `multipart/alternative` with a blank text part, no error (checked 2026-12-13) | Core never creates one that way. `the_original_comes_prepared_with_its_inline_parts` (#35) creates its HTML message as `htmlBody` and an inline attachment with a `cid`, which every server builds as `multipart/related` |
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
