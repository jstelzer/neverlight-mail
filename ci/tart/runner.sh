#!/bin/bash
# The self-hosted CI runner (#49): one throwaway Tart VM per GitHub job.
# launchd keeps it running (`just tart-install`); it can also run in a
# terminal. Each pass:
#
#   1. Make sure the image for main's fingerprint exists; build it if not
#      (between jobs, never during one). If the build fails, keep using the
#      newest image that exists and try again an hour later.
#   2. Clone the image to a job VM and start it on Softnet (lib.sh,
#      NL_NET_ARGS): internet only, no LAN, no host. Without a setuid
#      softnet it starts nothing and says why.
#   3. Register a single-use runner for it (generate-jitconfig). The token that
#      can do that stays here; the VM only sees the one-time config.
#   4. The VM's runner takes one job and exits. A VM that waits longer than
#      NL_MAX_IDLE_MIN without a job is replaced, so new images get used.
#   5. Stop and delete the VM and its runner registration, whatever happened.
#
# Stopping (#53): `just tart-install` / `tart-uninstall` create $NL_HOME/drain.
# An idle VM is released (registration removed first, so no job can arrive)
# and deleted; a running job finishes first. Then the service exits 0, which
# launchd leaves stopped. SIGTERM is the hard stop: the VM goes at once.
#
# The token comes from the login keychain:
#   security add-generic-password -s neverlight-ci -a github -w
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lib.sh"
. "$here/notify.sh"

LABEL=${NL_CI_LABEL:-neverlight-tart}
REF=${NL_CI_REF:-main}
MAX_IDLE_MIN=${NL_MAX_IDLE_MIN:-360}
REBUILD_RETRY_SEC=3600
DRAIN="$NL_HOME/drain"

vm=""
runner_id=""
failed_fp=""
failed_at=0

token() { security find-generic-password -s neverlight-ci -a github -w; }
gh_api() { GH_TOKEN=$(token) gh api "$@"; }

cleanup() {
    if [ -n "$vm" ]; then
        discard_vm "$vm"
        log "deleted $vm"
    fi
    if [ -n "$runner_id" ]; then
        # Gone already if it ran a job (single-use); 404 is fine.
        gh_api -X DELETE "repos/$NL_GH_REPO/actions/runners/$runner_id" >/dev/null 2>&1 || true
    fi
    vm=""
    runner_id=""
}
trap 'cleanup; exit 0' TERM INT

# sleep that a signal interrupts: bash runs a trap only between commands, and
# `wait` returns as soon as one arrives.
nap() {
    sleep "$1" &
    wait $!
}

newest_image() {
    tart list --source local --format json |
        python3 -c 'import sys, json
vms = [v for v in json.load(sys.stdin) if v["Name"].startswith("nl-ci-") and not v["Name"].startswith("nl-ci-build-")]
vms.sort(key=lambda v: v.get("Accessed", ""))
print(vms[-1]["Name"] if vms else "")'
}

# The image for REF's current fingerprint, building it if needed.
current_image() {
    local commit fp
    if commit=$(fetch_ref "$REF") && fp=$(fingerprint "$commit"); then
        if image_exists "nl-ci-$fp"; then
            [ "$(state_get result)" = ok ] && [ "$(state_get fingerprint)" = "$fp" ] ||
                report_built "$fp" "$commit"
            echo "nl-ci-$fp"
            return 0
        fi
        if [ "$fp" != "$failed_fp" ] || [ $((SECONDS - failed_at)) -ge "$REBUILD_RETRY_SEC" ]; then
            report_building "$fp" "$commit"
            if "$here/build-image.sh" "$REF"; then
                report_built "$fp" "$commit"
                return 0
            fi
            failed_fp=$fp
            failed_at=$SECONDS
            log "image build for $fp failed; retrying in $((REBUILD_RETRY_SEC / 60)) min"
            report_failed "$fp" "$commit" "$(newest_image)"
        fi
    else
        log "couldn't read $REF; using the newest image"
    fi
    local fallback
    fallback=$(newest_image)
    [ -n "$fallback" ] && echo "$fallback"
}

# Remove the runner's registration if it has no job. GitHub refuses to delete
# a busy runner, so success also means no job can reach this VM any more.
release_idle_runner() {
    gh_api -X DELETE "repos/$NL_GH_REPO/actions/runners/$runner_id" >/dev/null 2>&1 || return 1
    runner_id=""
}

run_one() {
    local image=$1 jit cfg
    vm="nl-job-$(date +%Y%m%d-%H%M%S)"
    tart clone "$image" "$vm" || return 1
    tart set "$vm" --cpu "$NL_CPU" --memory "$NL_MEMORY_MB" --random-mac || return 1
    tart run --no-graphics --no-audio "${NL_NET_ARGS[@]}" "$vm" >/dev/null 2>&1 &
    wait_for_vm "$vm" 300 || { log "$vm didn't start"; return 1; }

    jit=$(gh_api -X POST "repos/$NL_GH_REPO/actions/runners/generate-jitconfig" \
        -f name="$vm" -F runner_group_id=1 -f "labels[]=$LABEL" -f work_folder=_work) ||
        { log "couldn't register a runner"; return 1; }
    runner_id=$(printf '%s' "$jit" | python3 -c 'import sys, json; print(json.load(sys.stdin)["runner"]["id"])')
    cfg=$(printf '%s' "$jit" | python3 -c 'import sys, json; print(json.load(sys.stdin)["encoded_jit_config"])')
    log "$vm ($image) waiting for a job as runner $runner_id"

    # The config goes in on stdin, so it's never in a process list. A runner
    # started from a JIT config ignores its .path and .env (provision.sh
    # writes them), so load them here: every job gets that PATH (cargo, mise)
    # and CARGO_TARGET_DIR.
    printf '%s\n' "$cfg" |
        tart exec -i "$vm" zsh -lc 'read -r c; cd ~/actions-runner && export PATH="$(cat .path)" && set -a && . ./.env && set +a && exec ./run.sh --jitconfig "$c"' \
            >>"$NL_HOME/job.log" 2>&1 &
    local pid=$! started=$SECONDS next_release=0 why=""
    while kill -0 "$pid" 2>/dev/null; do
        nap 5
        if [ -e "$DRAIN" ]; then
            why="draining"
        elif [ $((SECONDS - started)) -ge $((MAX_IDLE_MIN * 60)) ]; then
            why="idle for $MAX_IDLE_MIN min"
        else
            continue
        fi
        # Busy: the job finishes and the runner exits by itself; ask again
        # in a minute rather than every pass.
        [ "$SECONDS" -ge "$next_release" ] || continue
        if release_idle_runner; then
            log "$vm released ($why)"
            kill "$pid" 2>/dev/null
            break
        fi
        next_release=$((SECONDS + 60))
    done
    wait "$pid" 2>/dev/null
    log "$vm finished"
}

log "runner service starting (ref $REF, label $LABEL)"
while true; do
    if [ -e "$DRAIN" ]; then
        log "drained; stopping"
        exit 0
    fi
    if ! softnet_ready; then
        nap 300
        continue
    fi
    image=$(current_image)
    if [ -z "$image" ]; then
        log "no image to run; waiting"
        nap 300
        continue
    fi
    run_one "$image" || nap 30
    cleanup
done
