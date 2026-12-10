# Apache James interop check (POC)

A throwaway Apache James 3.9.1 stack to run the core integration suites
against a third JMAP implementation (see #30). Not wired into CI: it is six
services, and free runners shouldn't host a Java mail server farm. Run it by
hand when checking interop.

Reach it at `http://127.0.0.1:18081/jmap/session`, WebAdmin at
`http://127.0.0.1:18082`.

## Running it

```sh
docker compose -f crates/core/tests/interop/james/compose.yaml up -d
```

Wait until the session endpoint answers 401 (the server is up, no user yet),
then create a user. WebAdmin generates a random password per run unless one
is pinned; find it in the logs:

```sh
docker compose -f crates/core/tests/interop/james/compose.yaml logs james |
    grep -o 'Generated WebAdmin password: .*' | tail -1
```

```sh
curl -X PUT -H "Password: <generated>" -H 'Content-Type: application/json' \
    -d '{"password":"admin-test-pass"}' \
    http://127.0.0.1:18082/users/admin@localhost
```

Then seed a message (ids come from the session and `Mailbox/query`; the ones
in `seed.json` are from one run and must be replaced) and run the suites:

```sh
export NEVERLIGHT_MAIL_SESSION_URL=http://127.0.0.1:18081/jmap/session
export NEVERLIGHT_MAIL_USER=admin@localhost
export NEVERLIGHT_MAIL_JMAP_TOKEN=admin-test-pass
export RUST_TEST_THREADS=1
cargo test -p neverlight-mail-core --test mailbox_query_body \
    --test flags_move_delete --test sync_push_search --test threads_paging
```

Tear it down with `docker compose -f .../compose.yaml down -v`.

## Deployment findings

These cost most of the spike; keep them.

- **Only the `distributed` distribution has JMAP.** `memory`, `jpa` and
  `demo` images don't ship the module (no `jmap.properties`, no JMAP jars).
- **Cassandra 5 breaks startup.** James's startup check calls `dateof()`,
  removed in Cassandra 5, so the stack needs Cassandra 4.1 (James's own
  compose pins 5.0.9 and fails with `Unknown function 'dateof'`).
- **Don't override the RabbitMQ user.** The image's `rabbitmq.properties`
  hardcodes management `guest`/`guest`, and RabbitMQ only accepts `guest`
  from localhost, so a custom user fails with 401 at startup.
- **Object storage is `s3.docker.test:8000` with `accessKey1`/`secretKey1`.**
  The scality container needs a network alias `s3.docker.test` and exactly
  those credentials, matching `blob.properties`.
- **The session advertises `http://localhost` by default.** Set
  `url.prefix` to the reachable base URL (`jmap.properties` here) or the
  client follows URLs it can't reach.
- **Authentication is HTTP Basic only.** No OAuth, so `oauth_signin` cannot
  run here. Mailbox, query, body, flags, move, sync, EventSource push and
  threads all work.
- **There is no mail in the image.** Everything comes from `Email/set`
  seeding.
- **No primary account capability.** `primaryAccounts` is empty in the
  session; take the account id from `accounts | keys[0]`.

## What the suites found

- `Email/query` omits `total` even with `calculateTotal`: fixed in core
  (`QueryResult.total` is now `Option<u32>`).
- An unknown email id in `Email/set` returns `invalidArguments` ("Invalid
  UUID string") instead of `notFound`: #41, James non-conformance.
- A transient `invalidArguments` from `Email/query` right after a message is
  indexed: #41, matrix note.
- `canCalculateChanges: false`: permitted by RFC 8620, already handled by
  resyncing on `cannotCalculateChanges`.

## For CI later

Local Docker on Apple Silicon runs every image as arm64. GitHub's
ubuntu-24.04 runners are amd64: OpenSearch, Cassandra and RabbitMQ publish
multi-arch, but the scality S3 image is pinned by digest and must be checked
for an amd64 manifest before any of this is trusted in CI.
