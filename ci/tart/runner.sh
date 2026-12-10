#!/bin/bash
# The self-hosted CI runner (#49): one throwaway Tart VM per GitHub job.
# launchd keeps it running (`just tart-install`); it can also run in a
# terminal. Each pass:
#
#   1. Make sure the image for main's fingerprint exists; build it if not
#      (between jobs, never during one). If the build fails, keep using the
#      newest image that exists and try again an hour later.
#   2. Clone the image to a job VM and start it.
#   3. Register a single-use runner for it (generate-jitconfig). The token that
#      can do that stays here; the VM only sees the one-time config.
#   4. The VM's runner takes one job and exits. A VM that waits longer than
#      NL_MAX_IDLE_MIN without a job is replaced, so new images get used.
#   5. Stop and delete the VM and its runner registration, whatever happened.
#
# The token comes from the login keychain:
#   security add-generic-password -s neverlight-ci -a github -w
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lib.sh"

LABEL=neverlight-tart
REF=${NL_CI_REF:-main}
MAX_IDLE_MIN=${NL_MAX_IDLE_MIN:-360}
REBUILD_RETRY_SEC=3600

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
            echo "nl-ci-$fp"
            return 0
        fi
        if [ "$fp" != "$failed_fp" ] || [ $((SECONDS - failed_at)) -ge "$REBUILD_RETRY_SEC" ]; then
            if "$here/build-image.sh" "$REF"; then
                return 0
            fi
            failed_fp=$fp
            failed_at=$SECONDS
            log "image build for $fp failed; retrying in $((REBUILD_RETRY_SEC / 60)) min"
        fi
    else
        log "couldn't read $REF; using the newest image"
    fi
    local fallback
    fallback=$(newest_image)
    [ -n "$fallback" ] && echo "$fallback"
}

runner_busy() {
    gh_api "repos/$NL_GH_REPO/actions/runners/$runner_id" -q .busy 2>/dev/null
}

run_one() {
    local image=$1 jit cfg
    vm="nl-job-$(date +%Y%m%d-%H%M%S)"
    tart clone "$image" "$vm" || return 1
    tart set "$vm" --cpu "$NL_CPU" --memory "$NL_MEMORY_MB" --random-mac || return 1
    tart run --no-graphics --no-audio "$vm" >/dev/null 2>&1 &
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
    local pid=$! started=$SECONDS
    while kill -0 "$pid" 2>/dev/null; do
        sleep 60
        if [ $((SECONDS - started)) -ge $((MAX_IDLE_MIN * 60)) ] && [ "$(runner_busy)" = false ]; then
            log "$vm idle for $MAX_IDLE_MIN min; replacing it"
            kill "$pid" 2>/dev/null
            break
        fi
    done
    wait "$pid" 2>/dev/null
    log "$vm finished"
}

log "runner service starting (ref $REF, label $LABEL)"
while true; do
    image=$(current_image)
    if [ -z "$image" ]; then
        log "no image to run; waiting"
        sleep 300
        continue
    fi
    run_one "$image" || sleep 30
    cleanup
done
