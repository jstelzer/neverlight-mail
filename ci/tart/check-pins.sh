#!/bin/bash
# Compare the pins in pins.env with what's newest upstream (#49). Exits 1
# when any pin is behind, so the weekly Tart pins workflow fails and says
# which. Bumping a pin changes the image fingerprint; the runner then builds
# a new image. Runs anywhere with curl and python3 (no Tart needed).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/pins.env"

json() { python3 -c "import sys, json; print(json.load(sys.stdin)$1)"; }
behind=0
report() { # name pinned newest
    if [ "$2" = "$3" ]; then
        printf '%-8s %s (current)\n' "$1" "$2"
    else
        printf '%-8s %s -> %s\n' "$1" "$2" "$3"
        behind=1
    fi
}

repo=${BASE_TAG%:*}
repo=${repo#ghcr.io/}
tag=${BASE_TAG##*:}
token=$(curl -sSf "https://ghcr.io/token?scope=repository:$repo:pull" | json '["token"]')
newest=$(curl -sSfI -H "Authorization: Bearer $token" \
    -H 'Accept: application/vnd.oci.image.manifest.v1+json, application/vnd.oci.image.index.v1+json' \
    "https://ghcr.io/v2/$repo/manifests/$tag" | tr -d '\r' | awk -F': ' 'tolower($1)=="docker-content-digest"{print $2}')
report base "${BASE_IMAGE##*@}" "$newest"

latest() {
    curl -sSf ${GITHUB_TOKEN:+-H "Authorization: Bearer $GITHUB_TOKEN"} \
        "https://api.github.com/repos/$1/releases/latest" | json '["tag_name"]' | sed 's/^v//'
}
report runner "$RUNNER_VERSION" "$(latest actions/runner)"
report mise "$MISE_VERSION" "$(latest jdx/mise)"
report rustup "$RUSTUP_VERSION" \
    "$(curl -sSf https://static.rust-lang.org/rustup/release-stable.toml | awk -F"'" '/^version/{print $2}')"

exit "$behind"
