# Shared by the CI host scripts (#49). Sourced, not run.

NL_HOME="${NL_CI_HOME:-$HOME/Library/Application Support/neverlight-ci}"
# NL_CI_REPO_URL (a path) builds from a local clone instead, for testing.
NL_REPO_URL="${NL_CI_REPO_URL:-https://github.com/jstelzer/neverlight-mail.git}"
NL_GH_REPO=jstelzer/neverlight-mail
# The host's own clone: images are built from what's pushed, never from a
# working tree.
NL_REPO="$NL_HOME/repo.git"
# The last image build's result (notify.sh; read by image-status.sh).
NL_STATE="$NL_HOME/image-state"
# VM size for image builds and jobs. Host: M5 Max, 18 cores, 64 GB.
# Measured 2026-12-15 (vm_stat in the guest; the rest of its RAM is file
# cache): a cold image build of main peaks at 13.3 GB used at 12 CPUs (375 s,
# no compression), a warm `just all` job at 12.8 GB. At 8 CPUs / 12 GB the
# cold build still passes (422 s, a little compression, no swap). The guest
# keeps every page it touches, so the host gives up all of this while the
# runner is on, idle VM included.
# Host since #268: a Mac mini, M5 Pro, 15 cores, 24 GB. A warm job at this
# size (2026-12-16, sampled each minute): host memory 58% free at its
# lowest, about 7 GB compressed, no swap; 4.5 minutes for the whole job.
NL_CPU="${NL_CPU:-12}"
NL_MEMORY_MB="${NL_MEMORY_MB:-16384}"

# What goes into an image; see pins.env.
NL_FINGERPRINT_FILES="ci/tart/pins.env ci/tart/provision.sh rust-toolchain.toml mise.toml mise.lock Cargo.lock"

log() { printf '%s %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" >&2; }

# Fetch a branch (or other ref) into the host's clone; print its commit.
fetch_ref() {
    mkdir -p "$NL_HOME"
    [ -d "$NL_REPO" ] || git init -q --bare "$NL_REPO"
    # A stalled connection fails the fetch instead of holding the runner loop
    # (no VM is started until it returns): under 1 KB/s for 30 s gives up, and
    # the caller falls back to the newest image. 2026-12-18: one fetch sat on
    # an open connection with nothing received, and jobs queued behind it.
    git -C "$NL_REPO" -c http.lowSpeedLimit=1024 -c http.lowSpeedTime=30 \
        fetch -q --force "$NL_REPO_URL" "+$1:refs/ci/head" &&
        git -C "$NL_REPO" rev-parse refs/ci/head
}

# The image fingerprint for a commit: 12 hex digits.
fingerprint() {
    local f
    for f in $NL_FINGERPRINT_FILES; do
        printf '== %s\n' "$f"
        git -C "$NL_REPO" show "$1:$f" || return 1
    done | shasum -a 256 | cut -c1-12
}

# Read BASE_IMAGE from a pins.env on stdin as data, not shell: exactly one
# `BASE_IMAGE=registry/path@sha256:<64 hex>` line, nothing else on it.
base_image_pin() {
    local lines
    lines=$(grep -E '^BASE_IMAGE=' || true)
    [ "$(printf '%s' "$lines" | grep -c '')" = 1 ] || return 1
    printf '%s\n' "$lines" |
        grep -xE 'BASE_IMAGE=[a-z0-9.-]+(:[0-9]+)?(/[a-z0-9._-]+)+@sha256:[0-9a-f]{64}' >/dev/null ||
        return 1
    printf '%s\n' "${lines#BASE_IMAGE=}"
}

# Every VM (jobs and image builds) runs on Softnet (#51): internet only.
# Softnet blocks private addresses, so the LAN, by default. It allows the host
# (the VM's gateway, for SSH into a VM); these rules block it too, except DNS,
# which the VM resolves through it. DHCP is answered before rules apply.
# `tart exec` doesn't use the VM's network, so it still works.
NL_NET_ARGS=(--net-softnet-block='@host'
    --net-softnet-allow='out proto udp @host port 53,out proto tcp @host port 53')

# Softnet must be setuid root: from launchd, Tart can't ask for a password.
# `brew upgrade softnet` installs a copy without the bit (`brew pin softnet`).
softnet_ready() {
    local bin
    bin=$(command -v softnet) || { log "softnet isn't installed: brew install cirruslabs/cli/softnet"; return 1; }
    bin=$(realpath "$bin")
    [ "$(stat -f %u "$bin")" = 0 ] && [ -u "$bin" ] && return 0
    log "softnet isn't setuid root: sudo chown root $bin && sudo chmod u+s $bin"
    return 1
}

image_exists() { tart list --source local --quiet | grep -qx "$1"; }

# Wait until the guest agent answers, up to $2 seconds.
wait_for_vm() {
    local deadline=$((SECONDS + $2))
    until tart exec "$1" true 2>/dev/null; do
        [ "$SECONDS" -lt "$deadline" ] || return 1
        sleep 3
    done
}

# Stop and delete a VM; quiet if it's already gone.
discard_vm() {
    tart stop "$1" >/dev/null 2>&1 || true
    tart delete "$1" >/dev/null 2>&1 || true
}
