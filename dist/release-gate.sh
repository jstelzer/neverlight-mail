#!/usr/bin/env bash
# Release only what main already tested (#59):
#
#   dist/release-gate.sh REF            (a tag, branch or commit)
#
# Passes when REF's commit is on main and every check main's ruleset requires
# finished on that commit with success. A required check that GitHub skipped
# there also passes: Dependency review runs on PRs only, so it's skipped on
# main's own runs. A check missing, still running or failed fails the gate.
#
# release.yml runs it before building, in place of running `just check`
# again: main only takes PRs whose required checks passed, and its pushes run
# them all again on the merged commit, so this asks for that result instead of
# repeating 4 minutes of it. `just release-gate v0.3.0` runs it locally (gh,
# signed in, and jq).
set -euo pipefail

ref=${1:?usage: release-gate.sh REF}
repo=${GITHUB_REPOSITORY:-$(gh repo view --json nameWithOwner --jq .nameWithOwner)}

sha=$(gh api "repos/$repo/commits/$ref" --jq .sha)
echo "release-gate: $ref is $sha"

# On main: main is the same commit or ahead of it.
status=$(gh api "repos/$repo/compare/main...$sha" --jq .status)
case "$status" in
identical | behind) echo "  ok  on main" ;;
*)
    echo "release-gate: $sha isn't on main ($status); release only what main tested" >&2
    exit 1
    ;;
esac

required=$(gh api "repos/$repo/rules/branches/main" \
    --jq '.[] | select(.type == "required_status_checks") | .parameters.required_status_checks[].context')
if [[ -z "$required" ]]; then
    echo "release-gate: main's ruleset requires no checks; nothing to go on" >&2
    exit 1
fi

# The latest run of each check on the commit.
runs=$(gh api --paginate "repos/$repo/commits/$sha/check-runs?filter=latest&per_page=100" \
    --jq '.check_runs[] | [.name, .status, (.conclusion // "")] | @tsv')

failed=0
while IFS= read -r check; do
    line=$(awk -F'\t' -v name="$check" '$1 == name' <<<"$runs" | head -1)
    if [[ -z "$line" ]]; then
        echo "  FAIL  $check: no run on this commit" >&2
        failed=1
        continue
    fi
    IFS=$'\t' read -r _ state conclusion <<<"$line"
    case "$state/$conclusion" in
    completed/success | completed/skipped) echo "  ok  $check: $conclusion" ;;
    completed/*)
        echo "  FAIL  $check: $conclusion" >&2
        failed=1
        ;;
    *)
        echo "  FAIL  $check: $state (wait for it to finish)" >&2
        failed=1
        ;;
    esac
done <<<"$required"

if ((failed)); then
    echo "release-gate: $ref didn't pass main's required checks" >&2
    exit 1
fi
echo "release-gate: $ref passed main's required checks"
