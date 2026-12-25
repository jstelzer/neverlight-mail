# neverlight-mail workspace
#
# App-specific recipes live with each app:
#   apps/cosmic/justfile  (install, icons)   -> just cosmic <recipe>
#   apps/tui/justfile                        -> just tui <recipe>
#   apps/macos/justfile   (FFI, Xcode, iOS)  -> just mac <recipe>

default: check

# Linux: the whole Rust workspace. macOS: that, plus the FFI crate, the macOS
# app (release build + Swift tests) and iOS (simulator + device). Apple builds
# are unsigned unless XCODE_SIGNING is set. CI runs exactly this on each runner.
# Build and test every target this host can build (what CI runs)
all: check apple

# file sizes, fmt check, clippy (warnings are errors), workspace tests
check: file-size tart-export-check check-architecture fmt clippy test lint-wpe relay-test

# Fail on a tracked .rs file over 500 lines or .swift file over 400
# (docs/code-conventions.md). Files that were already over when the check
# arrived are exempt at their size that day: they may shrink, not grow, and
# come off the list in the change that splits them (#19). The two Swift caps
# were raised once, by swift-format's first pass over the code (#33).
file-size:
    #!/usr/bin/env bash
    set -euo pipefail
    exempt='
    '
    git ls-files -- '*.rs' '*.swift' ':!:apps/macos/NeverlightMail/BridgeImport*/**' ':!:apps/macos/neverlight-mail-ffi/generated/**' |
        while IFS= read -r f; do printf '%s %s\n' "$(wc -l < "$f" | tr -d ' ')" "$f"; done |
        EXEMPT="$exempt" awk '
            BEGIN {
                n = split(ENVIRON["EXEMPT"], rows, "\n")
                for (i = 1; i <= n; i++) if (split(rows[i], kv, " ") == 2) cap[kv[1]] = kv[2]
            }
            {
                lines = $1; path = $2
                limit = (path ~ /\.swift$/) ? 400 : 500
                if (path in cap) {
                    seen[path] = 1
                    if (lines <= limit) { printf "%s: %d lines, under the %d limit now: remove it from the file-size exempt list\n", path, lines, limit; bad = 1 }
                    else if (lines > cap[path]) { printf "%s: grew from %d to %d lines; exempt files may only shrink (split it, #19)\n", path, cap[path], lines; bad = 1 }
                } else if (lines > limit) { printf "%s: %d lines, over the %d limit; split it (docs/code-conventions.md)\n", path, lines, limit; bad = 1 }
            }
            END {
                for (p in cap) if (!(p in seen)) { printf "%s: on the file-size exempt list but not tracked; remove it\n", p; bad = 1 }
                if (bad) exit 1
                print "file sizes ok"
            }'

fmt:
    cargo fmt --all -- --check

fmt-fix:
    cargo fmt --all

# Its tests need WPE WebKit 2.0, so they're `just test-wpe`.
# The Linux HTML view helper (apps/html-view-wpe, #36): ruff lint and format check
lint-wpe:
    cd apps/html-view-wpe && ruff check . && ruff format --check .
    # licenses.py's own tests (no WPE needed): the license table (#36)
    cd apps/html-view-wpe && python3 -m unittest -q tests.test_licenses

# CI's Ubuntu 24.04 has no WPE 2.0 API, so these run on a host that has it
# (abyss): the protocol and PNG, then the helper over its pipes, the leak test
# included. uv makes the venv.
# The Linux HTML view helper's tests (needs WPE WebKit 2.0)
test-wpe:
    cd apps/html-view-wpe && PYTHONPATH=src uv run --frozen python -m unittest -v

# The TLA+ models (crates/core/tla) run here, by hand, never in CI (#298):
# GitHub's runners would take minutes on models of tens of millions of
# states. Needs Java, and tla2tools.jar: $TLA2TOOLS, else the newest from
# the TLA+ VS Code extension. Each run gets a fresh metadir (a reused one
# threw spurious errors); TLC's trace files are removed. Extra args go to
# TLC.
# Model-check a TLA+ model by hand: `just tla Drafts`
tla model *args:
    #!/usr/bin/env bash
    set -euo pipefail
    jar="${TLA2TOOLS:-$(ls -d "$HOME"/.vscode/extensions/tlaplus.vscode-ide-*/tools/tla2tools.jar 2>/dev/null | sort -V | tail -1)}"
    if [ -z "$jar" ] || [ ! -f "$jar" ]; then
        echo "No tla2tools.jar: set TLA2TOOLS, or install the TLA+ VS Code extension" >&2
        exit 1
    fi
    command -v java >/dev/null || { echo "No java on PATH" >&2; exit 1; }
    cd crates/core/tla
    [ -f "{{model}}.tla" ] || { echo "No model crates/core/tla/{{model}}.tla" >&2; exit 1; }
    meta="$(mktemp -d)"
    trap 'rm -rf "$meta"; rm -f {{model}}_TTrace_*' EXIT
    java -XX:+UseParallelGC -cp "$jar" tlc2.TLC -workers auto -metadir "$meta" \
        -config "{{model}}.cfg" {{args}} "{{model}}.tla"

# The APNs relay's tests (apps/push-relay, #311), on Node's own runner
relay-test:
    cd apps/push-relay && node --test test/*.test.js

# Its modules and deploy.json's settings; secrets set before are kept.
# Needs CLOUDFLARE_API_TOKEN (Workers Scripts: Edit) and CLOUDFLARE_ACCOUNT_ID.
# Deploy the APNs relay to Cloudflare (apn.neverlight.com)
relay-deploy: relay-test
    #!/usr/bin/env bash
    set -euo pipefail
    : "${CLOUDFLARE_API_TOKEN:?set CLOUDFLARE_API_TOKEN (Workers Scripts: Edit)}"
    : "${CLOUDFLARE_ACCOUNT_ID:?set CLOUDFLARE_ACCOUNT_ID}"
    cd apps/push-relay
    curl -fsS -X PUT -o /dev/null -w "deployed: HTTP %{http_code}\n" \
        -H @<(printf 'Authorization: Bearer %s\n' "$CLOUDFLARE_API_TOKEN") \
        "https://api.cloudflare.com/client/v4/accounts/${CLOUDFLARE_ACCOUNT_ID}/workers/scripts/neverlight-push-relay" \
        -F "metadata=<deploy.json;type=application/json" \
        -F "worker.js=@src/worker.js;type=application/javascript+module" \
        -F "apns.js=@src/apns.js;type=application/javascript+module" \
        -F "capability.js=@src/capability.js;type=application/javascript+module"

# The value comes from stdin, never an argument:
# `op read op://… | just relay-secret APNS_KEY`.
# Set one of the relay's secrets (RELAY_KEY, APNS_KEY, APNS_KEY_ID)
relay-secret name:
    #!/usr/bin/env bash
    set -euo pipefail
    : "${CLOUDFLARE_API_TOKEN:?set CLOUDFLARE_API_TOKEN (Workers Scripts: Edit)}"
    : "${CLOUDFLARE_ACCOUNT_ID:?set CLOUDFLARE_ACCOUNT_ID}"
    jq -Rs --arg name "{{name}}" '{name: $name, text: ., type: "secret_text"}' |
        curl -fsS -X PUT -o /dev/null -w "{{name}}: HTTP %{http_code}\n" \
            -H @<(printf 'Authorization: Bearer %s\n' "$CLOUDFLARE_API_TOKEN") \
            -H 'Content-Type: application/json' --data-binary @- \
            "https://api.cloudflare.com/client/v4/accounts/${CLOUDFLARE_ACCOUNT_ID}/workers/scripts/neverlight-push-relay/secrets"

clippy:
    cargo clippy --locked --workspace --exclude neverlight-mail-ffi --all-targets -- -D warnings
    cargo clippy --locked -p neverlight-mail-core --features test-ca,server-tests --all-targets -- -D warnings

test:
    cargo test --locked --workspace --exclude neverlight-mail-ffi

# Dependency advisories (RustSec), licenses, bans and sources, per
# deny.toml. Fetches the advisory database, so it isn't part of `check`;
# the Security workflow runs it on push, PRs and weekly.
# Crate boundaries and code rules (#32). Each rule's failure says which
# documented rule it enforces.
# - Dependencies: every workspace member has a deny.toml of crates its own
#   tree must not contain (UI crates in core and oauth, HTTP clients in
#   html-safe-md, keyring in oauth, crates against the dependency flow). It's
#   checked with `cargo deny check bans` on that member's manifest, so the
#   graph is that crate's tree, not the workspace's.
# - HTTP clients: built only through neverlight_mail_oauth::http_client_builder()
#   (crates/oauth/CLAUDE.md), so TLS trust is decided in one place.
# - html-safe-md: no sockets in its code either (README: no network activity).
# - Lint suppressions: no #[allow(...)] or #[expect(...)] but the listed
#   exceptions (docs/code-conventions.md, "No suppression without discussion").
check-architecture:
    #!/usr/bin/env bash
    set -uo pipefail
    rc=0
    fail() { echo "check-architecture: $*" >&2; rc=1; }

    # Dependencies, per member. cargo-deny runs offline, from the locked
    # dependencies fetched here (a no-op once they're cached).
    cargo fetch --locked --quiet || { fail "cargo fetch failed: can't check dependencies"; exit 1; }
    while read -r dir; do
        if [ ! -f "$dir/deny.toml" ]; then
            fail "$dir has no deny.toml: every workspace member states the crates it must not depend on (#32)"
            continue
        fi
        if out=$(cargo deny --manifest-path "$dir/Cargo.toml" --offline --log-level error \
            --config "$dir/deny.toml" check bans 2>&1); then
            echo "dependencies ok: $dir"
        else
            echo "$out" >&2
            if grep -q 'banned' <<< "$out"; then
                fail "$dir: a dependency breaks a rule in $dir/deny.toml (above: the rule, and the path that pulled it in)"
            else
                fail "$dir: cargo deny couldn't check the dependencies (above)"
            fi
        fi
    done < <(cargo metadata --no-deps --format-version 1 --locked |
        jq -r --arg root "$PWD/" '.packages[].manifest_path | ltrimstr($root) | rtrimstr("/Cargo.toml")')

    files=$(git ls-files '*.rs')

    # HTTP clients start from http_client_builder().
    http_rule="every HTTP client starts from neverlight_mail_oauth::http_client_builder() (crates/oauth/CLAUDE.md)"
    for f in $files; do
        [ "$f" = crates/oauth/src/http.rs ] && continue
        hits=$(grep -nE 'reqwest::(Client|ClientBuilder)::(new|builder)|reqwest::(get|blocking)([^A-Za-z0-9_]|$)' "$f")
        if grep -qE '^use reqwest|[^A-Za-z0-9_]reqwest::\{' "$f"; then
            hits+=$(grep -nE '(^|[^A-Za-z0-9_:])(Client|ClientBuilder)::(new|builder)\(' "$f")
        fi
        [ -z "$hits" ] || fail "$f: $http_rule:"$'\n'"$hits"
    done

    # html-safe-md opens no sockets.
    hits=$(git ls-files 'crates/html-safe-md/*.rs' | xargs grep -nE 'std::net|TcpStream|UdpSocket|TcpListener')
    [ -z "$hits" ] || fail "html-safe-md makes no network requests (crates/html-safe-md/README.md):"$'\n'"$hits"

    # The store reads rows by column name (#159): a position reads whatever
    # column a reordered SELECT puts there, often without an error.
    hits=$(git ls-files 'crates/core/src/store/*.rs' | xargs grep -nE '\.get(::<.+>)?\([0-9]+\)')
    [ -z "$hits" ] || fail "the store reads rows by column name, row.get(\"column\"), not by position (#159; alias a computed column in the SELECT; for a slice, .first() or an index):"$'\n'"$hits"

    # Server data and state tokens are written only against a checked state
    # (#279: #269, #271, #274; contacts #295): in the store, an INSERT into
    # the server's tables, or any write to sync_state, sits in a function taking a
    # state_base::Current (proof the state was checked in that
    # transaction), or a test-only one. Exceptions: the schema steps, and
    # the reset after cannotCalculateChanges, which forgets the Email state
    # on purpose (#274).
    hits=$(git ls-files 'crates/core/src/store/*.rs' | grep -vE '_tests\.rs$|/schema\.rs$' | xargs awk '
        FNR == 1 { sig = ""; fname = ""; insig = 0; test = 0; pending = 0; done = 0 }
        done { next }
        /^#\[cfg\(test\)\]$/ { cfgtest = FNR }
        /^(mod |#\[path)/ && cfgtest == FNR - 1 { done = 1; next }
        /#\[cfg\((test|any\(test, feature = "server-tests"\))\)\]/ { pending = 1; next }
        /^[ \t]*(pub(\([^)]*\))? )?fn [a-z_0-9]+/ {
            fname = $0; sub(/^.*fn /, "", fname); sub(/[^a-z_0-9].*$/, "", fname)
            sig = $0; insig = ($0 !~ /\{/); test = pending; pending = 0; next
        }
        insig { sig = sig " " $0; if ($0 ~ /\{/) insig = 0; next }
        !/^[ \t]*(\/\/|#\[)/ { pending = 0 }
        /INSERT[A-Z ]* INTO (messages|folders|message_mailboxes|sync_state|contact_addresses|contact_books)([^a-z_]|$)|(UPDATE|DELETE FROM|REPLACE INTO) sync_state([^a-z_]|$)/ {
            if (test || sig ~ /Current</) next
            if (fname == "do_reset_coverage" && $0 ~ /DELETE FROM sync_state/) next
            line = $0; gsub(/^[ \t]+/, "", line)
            print FILENAME ":" FNR ": in " fname ": " line
        }
    ')
    [ -z "$hits" ] || fail "server data and state tokens are written only against a checked state (#279): take a state_base::Current from check() in the writing transaction:"$'\n'"$hits"

    # Refresh tokens are written only where a decision was made (#279, #277):
    # a sign-in's (setup/save.rs), an account's removal (config/file.rs),
    # the TUI's move to a config of its own (config/adopt.rs, #377);
    # an older version's token leaving the config file (clear_text.rs), never
    # over one stored already;
    # oauth_refresh.rs renews them, with the store it's given. Anything else
    # stores over a sign-in or brings a removed account back.
    token_refs='crates/core/src/secrets.rs crates/core/src/session.rs crates/core/src/config/removal.rs crates/core/src/config/adopt.rs crates/core/src/config/resolve.rs crates/core/src/setup/save.rs crates/core/src/clear_text.rs'
    token_writes='crates/core/src/config/removal.rs crates/core/src/setup/save.rs'
    for f in $(git ls-files '*.rs' | grep -v '_tests\.rs$'); do
        grep -vE '^[[:space:]]*//' "$f" | grep -q 'REFRESH_TOKENS' || continue
        [[ " $token_refs " == *" $f "* ]] || fail "$f uses REFRESH_TOKENS: only $token_refs do; renew through oauth_refresh (#279)"
        [[ " $token_writes " == *" $f "* ]] && continue
        perl -0ne 'exit 1 if /REFRESH_TOKENS\s*\.\s*(set|discard)\s*\(/' "$f" ||
            fail "$f writes or discards a refresh token: only $token_writes do, and oauth_refresh.rs (#279, #277)"
    done

    # Every async call the FFI bridge makes runs through guarded() (#283): a
    # panic in one would otherwise end swift-bridge's task without resuming
    # Swift's await, and the caller would wait forever.
    hits=$(git ls-files 'apps/macos/neverlight-mail-ffi/src/bridge/*.rs' | grep -vE '_tests\.rs$|/declarations/' | xargs awk '
        FNR == 1 { insig = 0; body = 0 }
        /pub async fn [a-z_0-9]+/ { insig = 1; at = FILENAME ":" FNR; name = $0; sub(/^.*fn /, "", name); sub(/[^a-z_0-9].*$/, "", name) }
        insig && /\{[ \t]*$/ { insig = 0; body = 1; next }
        body && NF { body = 0; if ($0 !~ /^[ \t]*guarded\(/) print at ": " name " does not start with guarded(" }
    ')
    [ -z "$hits" ] || fail "every async FFI function runs its body through guarded(async move { ... }).await, so a panic fails the call instead of leaving Swift waiting (#283):"$'\n'"$hits"

    # Lint suppressions: each attribute, joined if it spans lines, must be
    # one of these (path, lint, why). New ones need agreement first.
    exceptions='
    crates/core/src/store/commands.rs clippy::type_complexity pre-approved in docs/code-conventions.md
    apps/macos/neverlight-mail-ffi/src/bridge/mod.rs clippy::unnecessary_cast swift-bridge generated casts (CLAUDE.md)
    '
    while IFS=$'\t' read -r where attr; do
        path=${where%%:*}
        ok=""
        while read -r epath elint _; do
            [ -n "$epath" ] || continue
            [ "$path" = "$epath" ] && [[ $attr == *"($elint"* || $attr == *" $elint"* ]] && ok=1
        done <<< "$exceptions"
        [ -n "$ok" ] || fail "$where: $attr: no #[allow] or #[expect] without discussion (docs/code-conventions.md); fix the warning, or agree an exception and list it in this recipe"
    done < <(awk '
        FNR == 1 { open = 0 }
        !open && /#!?\[(cfg_attr\(.*)?(allow|expect)\(/ { open = 1; at = FILENAME ":" FNR; text = "" }
        open { line = $0; gsub(/^[ \t]+|[ \t]+$/, "", line); text = text (text == "" ? "" : " ") line
               if ($0 ~ /\)\]/) { print at "\t" text; open = 0 } }
    ' $files)

    [ $rc = 0 ] && echo "architecture ok: dependency rules for every member, HTTP clients, html-safe-md sockets, store rows by name, checked state writes, refresh-token writes, guarded async FFI calls, lint suppressions"
    exit $rc

# The Tart image build runs `just all` in a `git archive` export made a repo by
# ci/tart/export-repo.sh, not in a checkout. Make HEAD's export that way and
# check it's the same: HEAD's tree, nothing in `git status`. A difference
# breaks the image build only after merge (#69).
tart-export-check:
    #!/usr/bin/env bash
    set -euo pipefail
    dir=$(mktemp -d)
    trap 'rm -rf "$dir"' EXIT
    git archive --format=tar HEAD | tar -x -C "$dir"
    bash ci/tart/export-repo.sh "$dir"
    if [ "$(git -C "$dir" rev-parse 'HEAD^{tree}')" != "$(git rev-parse 'HEAD^{tree}')" ]; then
        echo "HEAD's export, made a repo by ci/tart/export-repo.sh, has a different tree than HEAD:" >&2
        diff <(git ls-tree -r HEAD) <(git -C "$dir" ls-tree -r HEAD) >&2 || true
        exit 1
    fi
    if [ -n "$(git -C "$dir" status --porcelain --ignored)" ]; then
        echo "HEAD's export, made a repo by ci/tart/export-repo.sh, isn't clean:" >&2
        git -C "$dir" status --short --ignored >&2
        exit 1
    fi
    echo "Tart image export matches HEAD"

# The Linux HTML view helper's Python dependencies (apps/html-view-wpe/uv.lock),
# for osv-scanner in check-security: cargo deny reads only Cargo.lock. Its
# allowed licenses: deny.toml's, plus the LGPL and MPL the helper exists to
# keep out of the clients (PyGObject, pycairo; #36). A dependency under any
# other license fails the check. Then licenses.toml, the licenses read from
# each package's source, must cover uv.lock at its versions (the SBOM's).
wpe_licenses := "MIT,Apache-2.0,BSD-2-Clause,BSD-3-Clause,ISC,Zlib,0BSD,MPL-1.1,MPL-2.0,LGPL-2.1,LGPL-2.1-only,LGPL-2.1-or-later,LGPL-3.0-only,LGPL-3.0-or-later"

check-security:
    cargo deny --locked check
    osv-scanner scan source --licenses="{{wpe_licenses}}" -L apps/html-view-wpe/uv.lock
    python3 apps/html-view-wpe/tools/licenses.py check

# Clippy for the FFI crate (warnings are errors); part of `apple`
clippy-ffi:
    cargo clippy --locked -p neverlight-mail-ffi --all-targets -- -D warnings

# Unit tests only for the FFI crate (Swift side: just mac xcode-test-debug)
test-ffi:
    cargo test --locked -p neverlight-mail-ffi

# Core integration tests against a real JMAP server. Credentials come from
# NEVERLIGHT_MAIL_JMAP_TOKEN / NEVERLIGHT_MAIL_USER if set, else from 1Password
# (`op`). The tests that send mail or drive Stalwart's sign-in are ignored
# here, and listed so; `-- --ignored <name>` runs one (sending needs
# NEVERLIGHT_MAIL_TEST_RECIPIENT and _RECIPIENT_TOKEN).
test-integration *args:
    #!/usr/bin/env bash
    set -euo pipefail
    from_1password() {
        command -v op >/dev/null || { echo "error: $1 not set and the 1Password CLI (op) isn't installed" >&2; exit 1; }
        op read "$2"
    }
    if [ -z "${NEVERLIGHT_MAIL_JMAP_TOKEN:-}" ]; then
        NEVERLIGHT_MAIL_JMAP_TOKEN="$(from_1password NEVERLIGHT_MAIL_JMAP_TOKEN op://Private/fastmail/jmap_token)"
    fi
    if [ -z "${NEVERLIGHT_MAIL_USER:-}" ]; then
        NEVERLIGHT_MAIL_USER="$(from_1password NEVERLIGHT_MAIL_USER op://Private/fastmail/username)"
    fi
    export NEVERLIGHT_MAIL_JMAP_TOKEN NEVERLIGHT_MAIL_USER
    exec cargo test --locked -p neverlight-mail-core --features server-tests --test mailbox_query_body --test flags_move_delete --test sync_push --test search --test send_identity --test threads_paging --test drafts_sync --test outbox --test rules_store --test rules_run --test oauth_signin {{args}}

# The core integration suites against Fastmail as two test users on our own
# account (#110): alice runs them and sends to bob, and the delivery check
# signs in as bob. Nothing touches anyone's real mail. Tokens come from
# NEVERLIGHT_MAIL_ALICE / NEVERLIGHT_MAIL_BOB (the `fastmail` environment's
# secrets in CI), else from 1Password. What `.github/workflows/fastmail.yml`
# runs, weekly; `just test-integration` is for a real account by hand.
test-fastmail *args:
    #!/usr/bin/env bash
    set -euo pipefail
    from_1password() {
        command -v op >/dev/null || { echo "error: $1 not set and the 1Password CLI (op) isn't installed" >&2; exit 1; }
        op read "$2"
    }
    alice="${NEVERLIGHT_MAIL_ALICE:-$(from_1password NEVERLIGHT_MAIL_ALICE op://Private/neverlight-mail-test-users/alice_jmap_token)}"
    bob="${NEVERLIGHT_MAIL_BOB:-$(from_1password NEVERLIGHT_MAIL_BOB op://Private/neverlight-mail-test-users/bob_jmap_token)}"
    export NEVERLIGHT_MAIL_SESSION_URL="https://api.fastmail.com/jmap/session"
    export NEVERLIGHT_MAIL_USER="alice@neverlight.com"
    export NEVERLIGHT_MAIL_JMAP_TOKEN="${alice}"
    export NEVERLIGHT_MAIL_TEST_RECIPIENT="bob@neverlight.com"
    export NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN="${bob}"
    # One at a time, as on the local servers: the tests share alice's mailboxes.
    export RUST_TEST_THREADS=1
    # Left out: Fastmail's per-message limit (50 MB) is above the local 25
    # MB cap, so the over-limit refusal can't be the server's; nothing can
    # sign in on Fastmail's page, the sealed grant (#151) included (OAuth
    # discovery still runs); and Fastmail shares no mailboxes over JMAP
    # (neither RFC 9670 nor James's extension). The test users' tokens
    # carry the vacation response's, Masked Email's and contacts' scopes.
    exec crates/core/tests/run-server-suites.sh server-tests "mailbox_query_body flags_move_delete sync_push search send_identity threads_paging drafts_sync outbox trusted_senders rules_store rules_run oauth_signin" \
        "attachments_over_the_servers_limit_are_refused_before_upload signs_in_then_refreshes denied_consent_ends_the_flow a_grant_sealed_for_another_host_signs_in_there a_mailbox_shared_read_only_refuses_changes" {{args}}

# Seed the Fastmail test user alice's inbox with the local servers' seed
# mail, once (#110): the suites search it, and Fastmail indexes new mail
# too slowly for a test to wait on. Running it again adds a second copy.
fastmail-seed:
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ -z "${NEVERLIGHT_MAIL_ALICE:-}" ]]; then
        command -v op >/dev/null || { echo "error: NEVERLIGHT_MAIL_ALICE not set and the 1Password CLI (op) isn't installed" >&2; exit 1; }
        NEVERLIGHT_MAIL_ALICE=$(op read op://Private/neverlight-mail-test-users/alice_jmap_token)
    fi
    NL_SEED_TOKEN="${NEVERLIGHT_MAIL_ALICE}" just _seed-alice https://api.fastmail.com/jmap/session ""
    echo "alice@neverlight.com's inbox seeded"

stalwart_dir := "crates/core/tests/stalwart"
stalwart_port := env("NL_STALWART_PORT", "18080")
stalwart_tls_port := env("NL_STALWART_TLS_PORT", "18443")
stalwart_ca := justfile_directory() / "target/stalwart/ca.pem"

# Start an empty Stalwart JMAP server (Docker Compose) with the test
# accounts in crates/core/tests/stalwart/accounts.json. JMAP over HTTPS on
# 127.0.0.1:18443 (NL_STALWART_TLS_PORT) with a certificate from a per-run
# test CA, written to target/stalwart/ca.pem; plain HTTP for setup and admin
# on 127.0.0.1:18080 (NL_STALWART_PORT). Replaces any server already running.
stalwart-up: stalwart-down
    #!/usr/bin/env bash
    set -euo pipefail
    url="http://127.0.0.1:{{stalwart_port}}"
    compose=(docker compose -f {{stalwart_dir}}/compose.yaml)
    admin=(-u admin:recovery-test-pass)
    api() { curl -sSf "${admin[@]}" -H 'Content-Type: application/json' "${url}/jmap/" -d @-; }
    wait_for() {
        for _ in $(seq 60); do "$@" >/dev/null 2>&1 && return 0; sleep 1; done
        echo "Stalwart didn't come up; logs:" >&2
        "${compose[@]}" logs --tail 40 >&2
        exit 1
    }
    domain_id() {
        api <<< '{"using":["urn:ietf:params:jmap:core","urn:stalwart:jmap"],"methodCalls":[["x:Domain/query",{"filter":{"name":"neverlight.test"}},"d"]]}' |
            jq -er '.methodResponses[0][1].ids[0]'
    }

    "${compose[@]}" up -d --quiet-pull
    # Bootstrap mode: no config.json yet, only the setup listener.
    wait_for curl -s -o /dev/null "${url}/"
    api < {{stalwart_dir}}/bootstrap.json | jq -e '.methodResponses[0][1].updated.singleton' >/dev/null
    "${compose[@]}" restart
    wait_for domain_id
    domain=$(domain_id)
    jq --arg d "${domain}" \
        '{using:["urn:ietf:params:jmap:core","urn:stalwart:jmap"],methodCalls:[["x:Account/set",{create: map_values(. + {domainId:$d})},"a"]]}' \
        {{stalwart_dir}}/accounts.json | api | jq -e '.methodResponses[0][1] | (.notCreated == null) and (.created | length > 0)' >/dev/null

    # Seed alice's inbox (seed.json): standard JMAP, as alice.
    as_alice() { curl -sSf -u alice@neverlight.test:alice-test-pass -H 'Content-Type: application/json' "${url}/jmap/" -d @-; }
    mail_using='["urn:ietf:params:jmap:core","urn:ietf:params:jmap:mail"]'
    account=$(curl -sSf -u alice@neverlight.test:alice-test-pass "${url}/jmap/session" |
        jq -er '.primaryAccounts["urn:ietf:params:jmap:mail"]')
    inbox=$(jq -n --argjson u "${mail_using}" --arg a "${account}" \
        '{using:$u,methodCalls:[["Mailbox/query",{accountId:$a,filter:{role:"inbox"}},"m"]]}' |
        as_alice | jq -er '.methodResponses[0][1].ids[0]')
    jq --argjson u "${mail_using}" --arg a "${account}" --arg inbox "${inbox}" '{using:$u,methodCalls:[["Email/set",{accountId:$a,create: map_values(
            del(.body) + {mailboxIds: {($inbox): true}, bodyValues: {b: {value: .body}}, textBody: [{partId: "b", type: "text/plain"}]}
        )},"s"]]}' {{stalwart_dir}}/seed.json | as_alice | jq -e '.methodResponses[0][1] | (.notCreated == null) and (.created | length > 0)' >/dev/null

    # TLS: a throwaway CA (kept for the tests) and a certificate for
    # 127.0.0.1 it signs, made in the container (it has openssl), installed
    # as Stalwart's default certificate. It takes effect on restart.
    mkdir -p "$(dirname {{stalwart_ca}})"
    tls=$(mktemp -d)
    "${compose[@]}" exec -T stalwart sh -ec '
        d=$(mktemp -d); cd "$d"
        openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 2 \
            -subj "/CN=neverlight-mail test CA" -keyout ca.key -out ca.pem \
            -addext basicConstraints=critical,CA:TRUE -addext keyUsage=critical,keyCertSign 2>/dev/null
        openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes \
            -subj "/CN=127.0.0.1" -keyout server.key -out server.csr 2>/dev/null
        printf "subjectAltName=IP:127.0.0.1,DNS:localhost\nextendedKeyUsage=serverAuth\nbasicConstraints=critical,CA:FALSE\n" > ext
        openssl x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 2 \
            -extfile ext -out server.pem 2>/dev/null
        tar cf - ca.pem server.pem server.key
        cd /; rm -rf "$d"' | tar xf - -C "${tls}"
    cp "${tls}/ca.pem" {{stalwart_ca}}
    cert=$(jq -n --rawfile c "${tls}/server.pem" --rawfile k "${tls}/server.key" \
        '{using:["urn:ietf:params:jmap:core","urn:stalwart:jmap"],methodCalls:[["x:Certificate/set",{create:{c:{certificate:{"@type":"Text",value:$c},privateKey:{"@type":"Text",secret:$k}}}},"c"]]}' |
        api | jq -er '.methodResponses[0][1].created.c.id')
    rm -rf "${tls}"
    jq -n --arg c "${cert}" '{using:["urn:ietf:params:jmap:core","urn:stalwart:jmap"],methodCalls:[["x:SystemSettings/set",{update:{singleton:{defaultCertificateId:$c}}},"s"]]}' |
        api | jq -e '.methodResponses[0][1].updated | has("singleton")' >/dev/null
    "${compose[@]}" restart
    tls_url="https://127.0.0.1:{{stalwart_tls_port}}"
    wait_for curl -sSf --cacert {{stalwart_ca}} -o /dev/null "${tls_url}/jmap/session"
    echo "Stalwart up at ${tls_url}/jmap/session (CA: target/stalwart/ca.pem; accounts: $(jq -r 'keys | join(", ")' {{stalwart_dir}}/accounts.json); alice's inbox seeded)"

# Stop the Stalwart test server and delete its data
stalwart-down:
    docker compose -f {{stalwart_dir}}/compose.yaml down -v --remove-orphans

# The core integration tests against a fresh Stalwart server, as alice.
# The server is removed afterwards.
test-stalwart *args: stalwart-up
    #!/usr/bin/env bash
    set -euo pipefail
    # On failure, show the server's side before it's removed.
    finish() {
        local status=$?
        if [[ ${status} -ne 0 ]]; then
            docker compose -f {{stalwart_dir}}/compose.yaml logs --no-color --tail 200 >&2 || true
        fi
        just stalwart-down >/dev/null 2>&1
        exit "${status}"
    }
    trap finish EXIT
    export NEVERLIGHT_MAIL_SESSION_URL="https://127.0.0.1:{{stalwart_tls_port}}/jmap/session"
    # Trusted only by builds with the test-ca feature (below).
    NEVERLIGHT_MAIL_TEST_CA_PEM=$(cat {{stalwart_ca}})
    export NEVERLIGHT_MAIL_TEST_CA_PEM
    export NEVERLIGHT_MAIL_USER="alice@neverlight.test"
    export NEVERLIGHT_MAIL_JMAP_TOKEN="alice-test-pass"
    # Sending stays inside the container: bob is a local account.
    export NEVERLIGHT_MAIL_TEST_RECIPIENT="bob@neverlight.test"
    export NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN="bob-test-pass"
    # One at a time: the tests share alice's newest message, and Stalwart
    # refuses concurrent changes to one message ("Another process modified
    # this message") where Fastmail merges them.
    export RUST_TEST_THREADS=1
    # oauth_signin's sign-in tests sign in through Stalwart's own sign-in
    # API. Left out: Stalwart's per-message limit (50 MB) is above the local
    # 25 MB cap, so the over-limit refusal can't be the server's; Masked
    # Email is Fastmail's own (#177); and Stalwart's Email/query doesn't
    # match a header of our own (`header` filter: no hits after a minute),
    # though it keeps and returns one (#339).
    crates/core/tests/run-server-suites.sh test-ca,server-tests "mailbox_query_body flags_move_delete sync_push search send_identity threads_paging drafts_sync outbox trusted_senders rules_store rules_run oauth_signin" \
        "attachments_over_the_servers_limit_are_refused_before_upload a_masked_address_is_changed_and_read_back rules_header_is_found" {{args}}

# The core integration suites against every test server, one after the
# other: what the Interop workflow runs, one job per server. Runs them all
# and fails if any failed.
test-interop:
    #!/usr/bin/env bash
    set -uo pipefail
    failed=()
    for server in stalwart cyrus james; do
        just test-${server} || failed+=("${server}")
    done
    if (( ${#failed[@]} )); then
        echo "Interop failed against: ${failed[*]}" >&2
        exit 1
    fi

cyrus_dir := "crates/core/tests/cyrus"
cyrus_port := env("NL_CYRUS_PORT", "18090")
cyrus_admin_port := env("NL_CYRUS_ADMIN_PORT", "18091")

# Start an empty Cyrus JMAP server (the Cyrus project's test image) with
# alice and bob (any password works) and alice's inbox seeded from the
# Stalwart seed. JMAP over plain HTTP on 127.0.0.1:18090 (NL_CYRUS_PORT).
# Replaces any server already running.
cyrus-up: cyrus-down
    #!/usr/bin/env bash
    set -euo pipefail
    url="http://127.0.0.1:{{cyrus_port}}"
    admin="http://127.0.0.1:{{cyrus_admin_port}}"
    compose=(docker compose -f {{cyrus_dir}}/compose.yaml)
    wait_for() {
        for _ in $(seq 60); do "$@" >/dev/null 2>&1 && return 0; sleep 1; done
        echo "Cyrus didn't come up; logs:" >&2
        "${compose[@]}" logs --tail 40 >&2
        exit 1
    }

    "${compose[@]}" up -d --quiet-pull
    wait_for curl -sSf -o /dev/null "${admin}/"
    # Users in the default domain: their login is alice@neverlight.test (or
    # alice), their account id `alice`.
    for user in alice bob; do
        curl -sSf -o /dev/null -T {{cyrus_dir}}/account.json "${admin}/api/${user}"
    done
    # The session is at /jmap/, found through the standard /.well-known/jmap.
    wait_for curl -sSfL -u alice@neverlight.test:x -o /dev/null "${url}/.well-known/jmap"
    just _seed-alice "${url}/.well-known/jmap" x
    echo "Cyrus up at ${url}/.well-known/jmap (alice, bob @neverlight.test, any password; alice's inbox seeded)"

# Seed alice's inbox from the Stalwart seed: standard JMAP, as alice, through
# the session at SESSION (followed if it redirects) with her PASSWORD.
# With an empty PASSWORD, as the account whose API token is in NL_SEED_TOKEN
# (a bearer token, kept off the command line): `just fastmail-seed`.
_seed-alice session password:
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ -n "{{password}}" ]]; then
        auth=(-u "alice@neverlight.test:{{password}}")
    else
        auth=(-H "Authorization: Bearer ${NL_SEED_TOKEN:?NL_SEED_TOKEN not set}")
    fi
    session=$(curl -sSfL "${auth[@]}" "{{session}}")
    api=$(jq -er '.apiUrl' <<<"${session}")
    account=$(jq -er '.primaryAccounts["urn:ietf:params:jmap:mail"]' <<<"${session}")
    as_alice() { curl -sSf "${auth[@]}" -H 'Content-Type: application/json' "${api}" -d @-; }
    mail_using='["urn:ietf:params:jmap:core","urn:ietf:params:jmap:mail"]'
    # Mailbox/get, not a query: James creates a new user's mailboxes on the
    # first get, and until then a query finds no inbox.
    inbox=$(jq -n --argjson u "${mail_using}" --arg a "${account}" \
        '{using:$u,methodCalls:[["Mailbox/get",{accountId:$a,properties:["role"]},"m"]]}' |
        as_alice | jq -er '[.methodResponses[0][1].list[] | select(.role == "inbox") | .id][0]')
    jq --argjson u "${mail_using}" --arg a "${account}" --arg inbox "${inbox}" '{using:$u,methodCalls:[["Email/set",{accountId:$a,create: map_values(
            del(.body) + {mailboxIds: {($inbox): true}, bodyValues: {b: {value: .body}}, textBody: [{partId: "b", type: "text/plain"}]}
        )},"s"]]}' {{stalwart_dir}}/seed.json | as_alice | jq -e '.methodResponses[0][1] | (.notCreated == null) and (.created | length > 0)' >/dev/null

# Stop the Cyrus test server
cyrus-down:
    docker compose -f {{cyrus_dir}}/compose.yaml down -v --remove-orphans

# The core integration tests against a fresh Cyrus server, as alice. No
# OAuth sign-in: Cyrus takes passwords. The server is removed afterwards.
test-cyrus *args: cyrus-up
    #!/usr/bin/env bash
    set -euo pipefail
    finish() {
        local status=$?
        if [[ ${status} -ne 0 ]]; then
            docker compose -f {{cyrus_dir}}/compose.yaml logs --no-color --tail 200 >&2 || true
        fi
        just cyrus-down >/dev/null 2>&1
        exit "${status}"
    }
    trap finish EXIT
    export NEVERLIGHT_MAIL_SESSION_URL="http://127.0.0.1:{{cyrus_port}}/.well-known/jmap"
    export NEVERLIGHT_MAIL_USER="alice@neverlight.test"
    export NEVERLIGHT_MAIL_JMAP_TOKEN="any-password"
    # Sending stays inside the container: bob is a local account.
    export NEVERLIGHT_MAIL_TEST_RECIPIENT="bob@neverlight.test"
    export NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN="any-password"
    # One at a time, as with Stalwart: the tests share alice's newest message.
    export RUST_TEST_THREADS=1
    # Not oauth_signin: Cyrus takes passwords only. Left out: the test image
    # turns the vacation response off (jmap_vacation: no, "buggy"), so its
    # session doesn't offer one; Masked Email is Fastmail's own (#177).
    crates/core/tests/run-server-suites.sh server-tests "mailbox_query_body flags_move_delete sync_push search send_identity threads_paging drafts_sync outbox trusted_senders rules_store rules_run" \
        "the_vacation_response_is_saved_and_read_back a_masked_address_is_changed_and_read_back" {{args}}

james_dir := "crates/core/tests/james"

# Start an empty Apache James JMAP server (the `memory` image, one container)
# with alice and bob and alice's inbox seeded from the Stalwart seed. JMAP
# over plain HTTP on 127.0.0.1:18081, WebAdmin on 18082. Replaces any server
# already running. amd64 only: Apple silicon runs it under emulation.
# Start an empty James test server with alice and bob
james-up: james-down
    #!/usr/bin/env bash
    set -euo pipefail
    url="http://127.0.0.1:18081"
    admin="http://127.0.0.1:18082"
    compose=(docker compose -f {{james_dir}}/compose.yaml)
    wait_for() {
        for _ in $(seq 120); do "$@" >/dev/null 2>&1 && return 0; sleep 1; done
        echo "James didn't come up; logs:" >&2
        "${compose[@]}" logs --tail 40 >&2
        exit 1
    }
    webadmin() {
        curl -sSf -o /dev/null -X PUT -H 'Password: james-admin-test-pass' \
            -H 'Content-Type: application/json' "${admin}$1" "${@:2}"
    }

    "${compose[@]}" up -d --quiet-pull
    # Up once JMAP refuses an anonymous session and WebAdmin answers; the
    # two come up separately.
    wait_for bash -c "curl -s -o /dev/null -w '%{http_code}' ${url}/jmap/session | grep -qx 401"
    wait_for curl -sSf -o /dev/null -H 'Password: james-admin-test-pass' "${admin}/domains"
    webadmin /domains/neverlight.test
    for user in alice bob; do
        webadmin "/users/${user}@neverlight.test" -d "{\"password\":\"${user}-test-pass\"}"
    done
    just _seed-alice "${url}/jmap/session" alice-test-pass
    echo "James up at ${url}/jmap/session (alice, bob @neverlight.test, password <user>-test-pass; alice's inbox seeded)"

# Stop the James test server
james-down:
    docker compose -f {{james_dir}}/compose.yaml down -v --remove-orphans

# The core integration tests against a fresh James server, as alice, minus
# what James is known to do differently (crates/core/docs/interop.md): no
# OAuth sign-in (passwords only); an unknown email id is invalidArguments, not
# notFound (#41); delivery to bob isn't checked, because the memory build's
# search can't find the test's `[neverlight test]` subject (the send and the
# Sent copy still are); its search ignores collapseThreads, and notKeyword
# fails late in the run (#222). The server is removed afterwards.
# The core integration tests against a fresh James server
test-james *args: james-up
    #!/usr/bin/env bash
    set -euo pipefail
    finish() {
        local status=$?
        if [[ ${status} -ne 0 ]]; then
            docker compose -f {{james_dir}}/compose.yaml logs --no-color --tail 200 >&2 || true
        fi
        just james-down >/dev/null 2>&1
        exit "${status}"
    }
    trap finish EXIT
    export NEVERLIGHT_MAIL_SESSION_URL="http://127.0.0.1:18081/jmap/session"
    export NEVERLIGHT_MAIL_USER="alice@neverlight.test"
    export NEVERLIGHT_MAIL_JMAP_TOKEN="alice-test-pass"
    # Sending stays inside the container: bob is a local account. The test
    # signs in as bob to confirm delivery.
    export NEVERLIGHT_MAIL_TEST_RECIPIENT="bob@neverlight.test"
    export NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN="bob-test-pass"
    # One at a time, as with Stalwart: the tests share alice's newest message.
    export RUST_TEST_THREADS=1
    # Not oauth_signin: James takes passwords only. Left out: James answers
    # an unknown id with invalidArguments, not notFound (#41); Masked Email
    # is Fastmail's own (#177); James has no JMAP contacts (#179); the
    # memory build's search ignores collapseThreads (every email is a hit,
    # so the thread and paging cases, #222), and after the full sequence of
    # suites a notKeyword condition stops excluding; a hasKeyword condition
    # also finds messages without the keyword (#339; crates/core/docs/interop.md).
    crates/core/tests/run-server-suites.sh server-tests "mailbox_query_body flags_move_delete sync_push search send_identity threads_paging drafts_sync outbox trusted_senders rules_store rules_run" \
        "updating_a_missing_email_is_not_found a_masked_address_is_changed_and_read_back contacts_are_synced_and_suggested a_thread_is_one_hit pages_follow_on_in_either_order an_excluded_keyword_narrows_the_search rules_keyword_finds_only_its_messages" {{args}}

# Release builds remap the build machine's paths (dependency sources under
# CARGO_HOME, the checkout, the target dir) so no home directory ends up in a
# shipped binary (#29). `trim-paths` would do this, but isn't stable yet.
cargo_home        := env("CARGO_HOME", home_directory() / ".cargo")
release_rustflags := "--remap-path-prefix=" + cargo_home + "=/cargo --remap-path-prefix=" + justfile_directory() + "=/build" + if env("CARGO_TARGET_DIR", "") == "" { "" } else { " --remap-path-prefix=" + env("CARGO_TARGET_DIR", "") + "=/target" }

# The COSMIC and terminal clients, desktop entry, icons and install script,
# in target/dist/. VERSION is the release tag (e.g. v0.1.0). Linux only (GNU
# tar). Built against this host's glibc: runs on distros as new or newer.
# Build the Linux release tarball
dist-linux version:
    #!/usr/bin/env bash
    set -euo pipefail
    arch="$(uname -m)"
    name="neverlight-mail-{{version}}-linux-${arch}"
    dist="target/dist"
    cargo_target="${CARGO_TARGET_DIR:-target}"
    stage="${dist}/${name}"
    res="apps/cosmic/resources"
    app_id="com.neverlight.email"

    RUSTFLAGS="{{release_rustflags}}" cargo build --locked --release -p neverlight-mail -p neverlight-mail-tui

    rm -rf "${stage}" "${dist}/${name}.tar.gz" "${dist}/${name}.tar.gz.sha256"
    install -Dm755 "${cargo_target}/release/neverlight-mail" "${stage}/bin/neverlight-mail"
    install -Dm755 "${cargo_target}/release/neverlight-mail-tui" "${stage}/bin/neverlight-mail-tui"
    install -Dm644 "${res}/${app_id}.desktop" "${stage}/share/applications/${app_id}.desktop"
    install -Dm644 "${res}/${app_id}.metainfo.xml" "${stage}/share/metainfo/${app_id}.metainfo.xml"
    for size in 16 32 48 64 128 256 512; do
        icon="share/icons/hicolor/${size}x${size}/apps/${app_id}.png"
        install -Dm644 "${res}/icons/hicolor/${size}x${size}/apps/${app_id}.png" "${stage}/${icon}"
    done
    install -Dm644 apps/cosmic/LICENSE "${stage}/LICENSE-MIT"
    install -Dm644 apps/cosmic/LICENSE-APACHE "${stage}/LICENSE-APACHE"
    # The HTML view helper (#36): its sources and lock; install.sh links
    # bin/nl-html-view to the launcher, which makes its venv with uv.
    helper="share/neverlight-mail/html-view"
    install -Dm755 apps/html-view-wpe/nl-html-view "${stage}/${helper}/nl-html-view"
    install -Dm644 apps/html-view-wpe/pyproject.toml "${stage}/${helper}/pyproject.toml"
    install -Dm644 apps/html-view-wpe/uv.lock "${stage}/${helper}/uv.lock"
    for py in apps/html-view-wpe/src/nl_html_view/*.py; do
        install -Dm644 "${py}" "${stage}/${helper}/src/nl_html_view/$(basename "${py}")"
    done
    install -Dm755 dist/linux/install.sh "${stage}/install.sh"
    install -Dm644 dist/linux/README "${stage}/README"

    # Reproducible archive: fixed order, owner and timestamps (the commit's).
    mtime="$(git log -1 --format=%ct)"
    tar --sort=name --mtime="@${mtime}" --owner=0 --group=0 --numeric-owner \
        -C "${dist}" -cf - "${name}" | gzip -n > "${dist}/${name}.tar.gz"
    (cd "${dist}" && sha256sum "${name}.tar.gz" > "${name}.tar.gz.sha256")
    echo "${dist}/${name}.tar.gz"

# CycloneDX SBOMs of a release artifact's Rust dependencies, in DIR (#28):
# PLATFORM linux gives one per binary in the tarball
# (<artifact>.neverlight-mail.cdx.json, <artifact>.neverlight-mail-tui.cdx.json),
# plus the HTML view helper's Python dependencies, which its launcher installs
# from its uv.lock on first use (<artifact>.nl-html-view.cdx.json, uv's
# export, a preview feature in uv);
# macos one for the FFI library linked into the app (<artifact>.cdx.json),
# and one for the terminal client it carries (<artifact>.neverlight-mail-tui.cdx.json).
# release.yml attests each against its artifact and publishes them with it.
# cargo-cyclonedx writes a file into every workspace member; only the shipped
# ones are kept, the rest removed.
sbom version platform dir="target/dist":
    #!/usr/bin/env bash
    set -euo pipefail
    case "{{platform}}" in
    linux)
        arch="$(uname -m)"
        [ "$arch" != arm64 ] || arch=aarch64 # macOS's name; Rust and Linux say aarch64
        target="${arch}-unknown-linux-gnu"
        artifact="neverlight-mail-{{version}}-linux-${arch}"
        keep="apps/cosmic:.neverlight-mail apps/tui:.neverlight-mail-tui"
        ;;
    macos)
        target=aarch64-apple-darwin
        artifact="NeverlightMail-{{version}}-macos-arm64"
        keep="apps/macos/neverlight-mail-ffi: apps/tui:.neverlight-mail-tui"
        ;;
    *) echo "sbom: platform is linux or macos, got {{platform}}" >&2; exit 1 ;;
    esac
    trap 'find . -name release-sbom.json -not -path "./target/*" -delete' EXIT
    cargo cyclonedx --format json --spec-version 1.5 --target "$target" \
        --override-filename release-sbom --quiet
    mkdir -p "{{dir}}"
    for entry in $keep; do
        out="{{dir}}/${artifact}${entry#*:}.cdx.json"
        cp "${entry%%:*}/release-sbom.json" "$out"
        echo "$out"
    done
    if [ "{{platform}}" = linux ]; then
        out="{{dir}}/${artifact}.nl-html-view.cdx.json"
        uv export --project apps/html-view-wpe --frozen --no-dev --quiet \
            --format cyclonedx1.5 --preview-features sbom-export --output-file "$out" >/dev/null
        # uv's export has no licenses: apps/html-view-wpe/licenses.toml's.
        python3 apps/html-view-wpe/tools/licenses.py fill "$out"
        echo "$out"
    fi

# Inspect the release artifacts for VERSION in DIR before publishing (#29):
# checksums, the tarball's files and binaries, the DMG's signatures,
# notarization, version, and that the app launches. release.yml runs the same
# script; this reproduces a failure locally. The DMG checks need macOS.
verify-artifacts version dir="target/dist":
    bash dist/verify-artifacts.sh {{version}} {{dir}}

# Whether REF (a tag, branch or commit) is on main with every check main's
# ruleset requires passed on it (#59): release.yml's gate, which stands in for
# running the checks again. Needs gh, signed in.
release-gate ref:
    dist/release-gate.sh {{ref}}

cosmic *args:
    just -f apps/cosmic/justfile {{args}}

tui *args:
    just -f apps/tui/justfile {{args}}

mac *args:
    just -f apps/macos/justfile {{args}}

# Apple targets (macOS hosts only)
[macos]
apple: apple-preflight clippy-ffi test-ffi
    #!/usr/bin/env bash
    set -euo pipefail
    export XCODE_SIGNING="${XCODE_SIGNING-CODE_SIGNING_ALLOWED=NO}"
    # The Swift tests run once, under Address Sanitizer (#33).
    for recipe in lint xcode-build xcode-test-asan-debug xcode-test-ios-sim xcode-build-ios; do
        echo "==> just mac $recipe"
        just -f apps/macos/justfile "$recipe"
    done
    # Every build above regenerated the FFI bindings (build.rs); they must
    # match what's committed (#33).
    generated=apps/macos/neverlight-mail-ffi/generated
    if [[ -n "$(git status --porcelain -- "${generated}")" ]]; then
        git status --short -- "${generated}" >&2
        git --no-pager diff --stat -- "${generated}" >&2
        echo "The generated FFI bindings differ from the committed ones: commit ${generated}/ (regenerated by any FFI build), or find why codegen changed." >&2
        exit 1
    fi
    echo "✓ Apple targets: Swift lint, macOS app (release + tests under ASan), iOS simulator (tests), iOS device, FFI bindings current"

[linux]
apple:
    @echo "Skipping Apple targets (FFI, macOS app, iOS): not a macOS host"

[private]
[macos]
apple-preflight:
    #!/usr/bin/env bash
    set -euo pipefail
    if ! xcodebuild -version >/dev/null 2>&1; then
        echo "xcodebuild needs full Xcode, but the active developer dir is: $(xcode-select -p)" >&2
        echo "Fix: set DEVELOPER_DIR=/Applications/<Xcode>.app/Contents/Developer in mise.local.toml [env] (or sudo xcode-select -s ...)" >&2
        exit 1
    fi
    missing=$(comm -23 <(printf '%s\n' aarch64-apple-ios aarch64-apple-ios-sim) <(rustup target list --installed | sort))
    if [ -n "$missing" ]; then
        echo "Missing Rust targets: $missing" >&2
        echo "Fix: rustup target add $missing" >&2
        exit 1
    fi
    for tool in xcodegen rg; do
        command -v "$tool" >/dev/null || { echo "Missing tool: $tool (run: mise install)" >&2; exit 1; }
    done
    echo "Xcode: $(xcodebuild -version | head -1)"

# Linux build container (#129): Ubuntu 24.04 with the pinned toolchain and
# tools (ci/linux/), the checkout mounted, the cargo cache and target dir in
# named volumes. The command runs with no network (only `cargo fetch` gets
# one), unprivileged, on a read-only root. This machine's architecture by
# default; LINUX_PLATFORM=linux/amd64 for what the release ships (emulated on
# Apple silicon). For iterating, not releasing: published artifacts come from
# release.yml on GitHub's runners, which attests them.
#   just linux just check           # the Linux checks, COSMIC included
#   just linux just dist-linux v0.0.0
# Run a command in the Linux build container
[positional-arguments]
linux *cmd:
    ci/linux/run.sh "$@"

# A shell in the Linux build container
linux-shell:
    ci/linux/run.sh bash

# The COSMIC and terminal clients, built and installed on a Linux desktop
# box (#244). The box doesn't build: dist-linux runs in the Linux container
# for the box's architecture (emulated if it isn't this machine's), and the
# box installs that tarball into ~/.local with its install.sh, as a user
# would. HOST is an ssh destination; the script runs there under bash,
# whatever the login shell.
# Build the release tarball and install it on a Linux desktop box
linux-install host="abyss":
    #!/usr/bin/env bash
    set -euo pipefail
    case "$(ssh "{{host}}" uname -m)" in
    x86_64) arch=x86_64 platform=linux/amd64 ;;
    aarch64) arch=aarch64 platform=linux/arm64 ;;
    *) echo "linux-install: {{host}} isn't x86_64 or aarch64" >&2; exit 1 ;;
    esac
    version="$(git describe --tags --match 'v*' --dirty)"
    LINUX_PLATFORM="${platform}" ci/linux/run.sh just dist-linux "${version}"
    name="neverlight-mail-${version}-linux-${arch}.tar.gz"
    tarball="target/dist/${name}"
    remote="$(ssh "{{host}}" mktemp -d /tmp/neverlight-install.XXXXXX)"
    scp -q "${tarball}" "${tarball}.sha256" "{{host}}:${remote}/"
    ssh "{{host}}" bash -s -- "${remote}" "${name}" <<'EOF'
    set -euo pipefail
    cd "$1"
    trap 'rm -rf "$1"' EXIT
    sha256sum --quiet -c "$2.sha256"
    tar -xzf "$2"
    "./${2%.tar.gz}/install.sh"
    EOF
    echo "✓ ${name} installed on {{host}}"

# Delete the Linux container's images and volumes (cargo cache, target dirs)
linux-clean:
    #!/usr/bin/env bash
    set -euo pipefail
    docker image ls --format '{{{{.Repository}}:{{{{.Tag}}' neverlight-linux | xargs -r docker image rm
    docker volume ls --format '{{{{.Name}}' --filter name=neverlight-linux- | xargs -r docker volume rm

# Self-hosted CI runner: one throwaway Tart VM per Apple job, on this Mac
# (#49; scripts and setup in ci/tart/).
tart_home  := env("NL_CI_HOME", home_directory() / "Library/Application Support/neverlight-ci")
tart_logs  := home_directory() / "Library/Logs/neverlight-ci"
tart_plist := home_directory() / "Library/LaunchAgents/com.neverlight.ci-runner.plist"

# Build the CI VM image for a branch (default main); the runner builds main's itself when its inputs change
[macos]
tart-image ref="main":
    ci/tart/build-image.sh {{ref}}

# Stop the runner service without cutting off a job (#53): an idle VM stops
# at once, a running job finishes first. Ctrl-C leaves the service draining
# (no new jobs) until tart-install runs again.
[private]
[macos]
tart-drain:
    #!/usr/bin/env bash
    set -euo pipefail
    svc="gui/$(id -u)/com.neverlight.ci-runner"
    launchctl print "$svc" >/dev/null 2>&1 || exit 0
    pid() { launchctl print "$svc" 2>/dev/null | awk '$1 == "pid" { print $3 }'; }
    if ! grep -q '^DRAIN=' "{{tart_home}}/bin/runner.sh" 2>/dev/null; then
        # Installed before draining existed: it ignores the file, so this
        # once it's a hard stop. Check `just tart-status` for a running job.
        echo "The installed runner can't drain (it predates #53): stopping it directly."
    elif [ -n "$(pid)" ]; then
        mkdir -p "{{tart_home}}"
        touch "{{tart_home}}/drain"
        echo "Draining the runner: an idle VM stops now, a running job finishes first."
        waited=0
        while [ -n "$(pid)" ]; do
            sleep 5
            waited=$((waited + 5))
            if [ $((waited % 60)) -eq 0 ]; then
                echo "  still finishing a job ($((waited / 60)) min)"
            fi
        done
    fi
    launchctl bootout "$svc" 2>/dev/null || true
    while launchctl print "$svc" >/dev/null 2>&1; do sleep 1; done
    rm -f "{{tart_home}}/drain"

# Install (or update) and start the runner service from this checkout's ci/tart
[macos]
tart-install: tart-drain
    #!/usr/bin/env bash
    set -euo pipefail
    if ! security find-generic-password -s neverlight-ci -a github >/dev/null 2>&1; then
        echo "No GitHub token in the keychain. Add it with:" >&2
        echo "  security add-generic-password -s neverlight-ci -a github -w" >&2
        exit 1
    fi
    mkdir -p "{{tart_home}}/bin" "{{tart_logs}}" "$(dirname "{{tart_plist}}")"
    cp ci/tart/lib.sh ci/tart/notify.sh ci/tart/build-image.sh ci/tart/runner.sh ci/tart/toggle.sh "{{tart_home}}/bin/"
    sed -e "s|__NL_HOME__|{{tart_home}}|" -e "s|__LOGS__|{{tart_logs}}|" \
        ci/tart/com.neverlight.ci-runner.plist > "{{tart_plist}}"
    launchctl bootstrap "gui/$(id -u)" "{{tart_plist}}"
    echo "Runner started. Log: {{tart_logs}}/runner.log"

# Turn the installed runner off (APPLE_RUNNER deleted, service drains; stays
# off across logins) or on, without waiting for a job (ci/tart/toggle.sh)
[macos]
tart-toggle state="toggle":
    @"{{tart_home}}/bin/toggle.sh" {{state}}

# An app that toggles the runner: ~/Applications/Neverlight CI Runner.app
# (Spotlight, Dock, or a Shortcuts/Automator step); needs tart-install first
[macos]
tart-toggle-app:
    #!/usr/bin/env bash
    set -euo pipefail
    app="$HOME/Applications/Neverlight CI Runner.app"
    mkdir -p "$HOME/Applications"
    rm -rf "$app"
    osacompile -o "$app" -e \
        'do shell script "\"$HOME/Library/Application Support/neverlight-ci/bin/toggle.sh\" toggle"'
    echo "Built $app"

# Stop (after any running job) and remove the runner service; images stay
[macos]
tart-uninstall: tart-drain
    rm -f "{{tart_plist}}"

# The runner service's state, whether main's image is built, the tokens, VMs
# and recent log
[macos]
tart-status:
    -@launchctl print "gui/$(id -u)/com.neverlight.ci-runner" | grep -E '^\s*(state|pid|last exit code) ='
    -@ci/tart/image-status.sh
    @tart list --source local
    -@tail -n 20 "{{tart_logs}}/runner.log"

# Fail unless the runner is healthy and current: softnet ready, main's image
# built, tokens good (ci/tart/image-status.sh), and every pin in
# ci/tart/pins.env the newest upstream version
tart-check:
    #!/usr/bin/env bash
    set -uo pipefail
    rc=0
    bash -c '. ci/tart/lib.sh && softnet_ready' && echo "softnet  setuid root, ready" || rc=1
    ci/tart/image-status.sh || rc=1
    ci/tart/check-pins.sh || rc=1
    exit $rc
