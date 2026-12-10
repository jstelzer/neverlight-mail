# Image-build results, recorded and reported (#69). Sourced by runner.sh after
# lib.sh, not run.
#
# A failed build used to show only in runner.log: the runner keeps serving
# jobs from the previous image and retries hourly, so every check stays green.
# Now each build result goes to:
#   - $NL_STATE, which `just tart-status` and `just tart-check` read;
#   - a macOS notification, on a failure and on the next success after one;
#   - with the `github-notify` keychain token (Commit statuses and Issues,
#     read and write, this repo only), a `tart/image` commit status on the
#     commit built, and an issue labelled tart-image, opened on a failure and
#     closed by the next success.
# The token is optional: without it, or if GitHub refuses, the runner logs it
# and carries on. Nothing here can stop a job.

NL_NOTIFY_LABEL=tart-image
# The alert issue this runner opened (see open_alert_issue).
NL_ALERT_ISSUE="$NL_HOME/alert-issue"
notify_off_logged=""

# One field of the state file, read as data: `key=value` lines.
state_get() {
    [ -f "$NL_STATE" ] || return 0
    grep -m1 "^$1=" "$NL_STATE" | cut -d= -f2-
}

# state_put RESULT FINGERPRINT COMMIT NOTIFIED_FP
state_put() {
    mkdir -p "$NL_HOME"
    printf 'result=%s\nfingerprint=%s\ncommit=%s\nref=%s\ntime=%s\nnotified_fp=%s\n' \
        "$1" "$2" "$3" "$REF" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$4" >"$NL_STATE.tmp" &&
        mv "$NL_STATE.tmp" "$NL_STATE"
}

# A macOS notification. Text goes in as arguments, never as AppleScript.
mac_notify() {
    osascript - "$1" "$2" >/dev/null 2>&1 <<'APPLESCRIPT' || true
on run argv
    display notification (item 2 of argv) with title (item 1 of argv)
end run
APPLESCRIPT
}

# Read the token for this report; each report_* calls it first, outside any
# redirect, so "alerts off" reaches the log (once, until a token turns up).
notify_token=""
notify_load() {
    if notify_token=$(security find-generic-password -s neverlight-ci -a github-notify -w 2>/dev/null); then
        notify_off_logged=""
        return 0
    fi
    notify_token=""
    [ -n "$notify_off_logged" ] || log "no github-notify token in the keychain: GitHub alerts off"
    notify_off_logged=1
}

notify_api() {
    [ -n "$notify_token" ] || return 1
    GH_TOKEN=$notify_token gh api "$@"
}

# commit_status COMMIT STATE DESCRIPTION
commit_status() {
    notify_api -X POST "repos/$NL_GH_REPO/statuses/$1" -f state="$2" -f context=tart/image \
        -f description="$3" >/dev/null 2>&1 ||
        [ -z "$notify_token" ] || log "couldn't set the tart/image status on ${1:0:12}"
}

# The open alert issue's number, or nothing; fails without the token. The
# label search lags GitHub by seconds both ways (a new issue missing, a closed
# one still open), so the issue this runner opened is remembered, and every
# candidate is confirmed open by fetching it.
open_alert_issue() {
    local n
    notify_api "repos/$NL_GH_REPO" -q .id >/dev/null 2>&1 || return 1
    for n in "$(cat "$NL_ALERT_ISSUE" 2>/dev/null)" \
        "$(notify_api "repos/$NL_GH_REPO/issues?labels=$NL_NOTIFY_LABEL&state=open&per_page=1" \
            -q '.[0].number // empty' 2>/dev/null)"; do
        [[ $n =~ ^[0-9]+$ ]] || continue
        [ "$(notify_api "repos/$NL_GH_REPO/issues/$n" -q .state 2>/dev/null)" = open ] || continue
        echo "$n"
        return 0
    done
}

# alert_issue FINGERPRINT COMMIT FALLBACK_IMAGE: open an issue, or comment on
# the open one. The body has no log excerpt: the repo is public, and the log
# has the host's paths.
alert_issue() {
    local n body
    body="The Tart runner couldn't build \`nl-ci-$1\` for $REF at $2.

Jobs keep running on the previous image (\`${3:-none}\`), which doesn't have this commit's image inputs (\`ci/tart/pins.env\`, \`provision.sh\`, toolchain, \`mise.lock\`, \`Cargo.lock\`). The runner retries hourly. The build output is in \`runner.log\` on the runner host (\`just tart-status\`).

The next successful build closes this issue."
    n=$(open_alert_issue) || return 0
    if [ -n "$n" ]; then
        notify_api -X POST "repos/$NL_GH_REPO/issues/$n/comments" -f body="$body" >/dev/null 2>&1 ||
            log "couldn't comment on issue #$n"
        return 0
    fi
    notify_api "repos/$NL_GH_REPO/labels/$NL_NOTIFY_LABEL" >/dev/null 2>&1 ||
        notify_api -X POST "repos/$NL_GH_REPO/labels" -f name="$NL_NOTIFY_LABEL" -f color=d73a4a \
            -f description="The Tart runner's image build failed (#69)" >/dev/null 2>&1 || true
    n=$(notify_api -X POST "repos/$NL_GH_REPO/issues" -f title="Tart image build failed for $REF (nl-ci-$1)" \
        -f body="$body" -f "labels[]=$NL_NOTIFY_LABEL" -q .number 2>/dev/null) || {
        log "couldn't open an issue for the failed build"
        return 0
    }
    echo "$n" >"$NL_ALERT_ISSUE"
    log "opened issue #$n"
}

close_alert_issue() {
    local n
    n=$(open_alert_issue) || return 0
    [ -n "$n" ] || return 0
    notify_api -X POST "repos/$NL_GH_REPO/issues/$n/comments" \
        -f body="Built \`nl-ci-$1\` for $REF at $2; jobs run on it now." >/dev/null 2>&1
    notify_api -X PATCH "repos/$NL_GH_REPO/issues/$n" -f state=closed -f state_reason=completed \
        >/dev/null 2>&1 && log "closed issue #$n" && rm -f "$NL_ALERT_ISSUE" || log "couldn't close issue #$n"
}

# report_building FINGERPRINT COMMIT
report_building() {
    notify_load
    state_put building "$1" "$2" "$(state_get notified_fp)"
    commit_status "$2" pending "Building nl-ci-$1"
}

# report_built FINGERPRINT COMMIT: also for an image that turns up built (by
# `just tart-image`) while the state says otherwise.
report_built() {
    local notified
    notify_load
    notified=$(state_get notified_fp)
    state_put ok "$1" "$2" ""
    commit_status "$2" success "nl-ci-$1"
    [ -n "$notified" ] || return 0
    mac_notify "Neverlight CI" "Image nl-ci-$1 built for $REF; jobs use it now."
    close_alert_issue "$1" "$2"
}

# report_failed FINGERPRINT COMMIT FALLBACK_IMAGE: alerts once per
# fingerprint, not on every hourly retry.
report_failed() {
    local notified
    notify_load
    notified=$(state_get notified_fp)
    state_put failed "$1" "$2" "$1"
    commit_status "$2" failure "Image build failed: jobs use ${3:-no image}"
    [ "$notified" != "$1" ] || return 0
    mac_notify "Neverlight CI: image build failed" "nl-ci-$1 for $REF. Jobs use ${3:-no image}. See runner.log."
    alert_issue "$1" "$2" "$3"
}
