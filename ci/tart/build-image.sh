#!/bin/bash
# Build the CI VM image for a branch's current commit (#49):
#
#   build-image.sh [ref]     (default main)
#
# The image is `nl-ci-<fingerprint>` (lib.sh): the pinned base image,
# provisioned by that commit's ci/tart/provision.sh. Prints the image name.
# Does nothing if that image already exists. Older nl-ci-* images are deleted
# once the new one is built.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lib.sh"
softnet_ready

ref=${1:-main}
commit=$(fetch_ref "$ref")
fp=$(fingerprint "$commit")
image="nl-ci-$fp"
if image_exists "$image"; then
    echo "$image"
    exit 0
fi

# pins.env comes from the commit, so on the host it's data, never sourced:
# only BASE_IMAGE is needed here (provision.sh reads the rest in the VM).
BASE_IMAGE=$(git -C "$NL_REPO" show "$commit:ci/tart/pins.env" | base_image_pin) ||
    { log "ci/tart/pins.env at ${commit:0:12}: no valid BASE_IMAGE"; exit 1; }

build="nl-ci-build-$fp"
discard_vm "$build"
trap 'discard_vm "$build"' EXIT
log "building $image from $ref@${commit:0:12} on $BASE_IMAGE"
tart clone "$BASE_IMAGE" "$build"
tart set "$build" --cpu "$NL_CPU" --memory "$NL_MEMORY_MB" --random-mac
tart run --no-graphics --no-audio "${NL_NET_ARGS[@]}" "$build" >/dev/null 2>&1 &
wait_for_vm "$build" 300 || { log "VM didn't start"; exit 1; }

git -C "$NL_REPO" archive --format=tar "$commit" |
    tart exec -i "$build" bash -c 'rm -rf ~/nl-warm && mkdir ~/nl-warm && tar -x -C ~/nl-warm'
# `just all` lists tracked files (file-size check): make the export a repo.
# Committed, so it's clean like a checkout: `just all` fails if the generated
# FFI bindings differ from what's committed (#64), and staged-but-uncommitted
# files count as differing.
tart exec "$build" bash -c 'cd ~/nl-warm && git init -q && git add -A &&
    git -c user.name=nl-ci -c user.email=nl-ci@localhost -c commit.gpgsign=false commit -q -m export'
# Output goes to stderr, so stdout stays the image name.
tart exec "$build" zsh -lc 'bash ~/nl-warm/ci/tart/provision.sh' >&2

tart stop "$build"
tart rename "$build" "$image"
trap - EXIT
log "built $image"

for old in $(tart list --source local --quiet | grep '^nl-ci-' | grep -vx "$image" | grep -v '^nl-ci-build-'); do
    log "deleting old image $old"
    tart delete "$old"
done
echo "$image"
