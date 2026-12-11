#!/usr/bin/env bash
# Run core's integration suites against the server the environment names
# (NEVERLIGHT_MAIL_SESSION_URL etc.), for the server recipes in the
# workspace justfile (#42):
#
#   run-server-suites.sh FEATURES "SUITES" "SKIPS" [cargo test args...]
#
# FEATURES are core's cargo features (server-tests at least), SUITES the
# test binaries, SKIPS the tests this server leaves out (the recipe says
# why). Ignored tests (sending, Stalwart's sign-in) are included: a server
# recipe has what they need.
#
# Without extra args (a full run) it then checks the run against the suites'
# own list: every test not in SKIPS must have run and passed, and none may
# be left ignored. A run that executes nothing, or fewer tests than the
# suites hold, fails instead of passing. With args (a filter, say) only the
# exit status counts.
set -euo pipefail

features=$1
read -r -a suites <<<"$2"
read -r -a skips <<<"$3"
shift 3

cargo_args=(--locked -p neverlight-mail-core --features "${features}" --no-fail-fast)
for suite in "${suites[@]}"; do
    cargo_args+=(--test "${suite}")
done
libtest_args=(--include-ignored)
for skip in "${skips[@]}"; do
    libtest_args+=(--skip "${skip}")
done

if [[ $# -gt 0 ]]; then
    exec cargo test "${cargo_args[@]}" "$@" -- "${libtest_args[@]}"
fi

# Every test the suites hold, after this server's skips.
expected=$(cargo test "${cargo_args[@]}" -- "${libtest_args[@]}" --list --format terse 2>/dev/null |
    grep -c ': test$' || true)

log=$(mktemp)
trap 'rm -f "${log}"' EXIT
status=0
cargo test "${cargo_args[@]}" -- "${libtest_args[@]}" 2>&1 | tee "${log}" || status=$?

# "test result: ok. 6 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out"
read -r passed ignored < <(awk '/^test result:/ { p += $4; i += $8 } END { print p + 0, i + 0 }' "${log}")
echo "Inventory: ${passed} passed of ${expected} expected; ${ignored} ignored; skipped here: ${skips[*]:-none}"
if [[ ${status} -ne 0 ]]; then
    exit "${status}"
fi
if [[ ${expected} -eq 0 || ${passed} -ne ${expected} || ${ignored} -ne 0 ]]; then
    echo "error: the run doesn't account for every test: ${passed} passed, ${expected} expected, ${ignored} ignored" >&2
    exit 1
fi
