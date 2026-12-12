#!/usr/bin/env bash
# Build the Linux build image (#129) for PLATFORM (linux/arm64 or
# linux/amd64) unless it exists; print its tag. The tag is a hash of the
# image's inputs, so a pin change builds a new one.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
platform="$1"
arch="${platform#linux/}"

inputs=("$here/Dockerfile" "$here/pins.env" "$repo/rust-toolchain.toml" "$repo/mise.toml" "$repo/mise.lock")
fingerprint="$(cat "${inputs[@]}" | shasum -a 256 | cut -c1-12)"
tag="neverlight-linux:${fingerprint}-${arch}"

if ! docker image inspect "$tag" >/dev/null 2>&1; then
    context="$(mktemp -d)"
    trap 'rm -rf "$context"' EXIT
    cp "${inputs[@]}" "$context/"
    build_args=()
    while IFS='=' read -r key value; do
        [[ -z "$key" || "$key" == \#* || "$key" == BASE_TAG ]] && continue
        build_args+=(--build-arg "$key=$value")
    done < "$here/pins.env"
    echo "linux: building $tag" >&2
    docker build --platform "$platform" "${build_args[@]}" -t "$tag" "$context" >&2
    # The images this one replaces (older pins, same architecture).
    docker image ls --format '{{.Repository}}:{{.Tag}}' neverlight-linux |
        grep -- "-${arch}\$" | grep -vx "$tag" | xargs -r docker image rm >&2 || true
fi
echo "$tag"
