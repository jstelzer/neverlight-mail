#!/usr/bin/env bash
# Run a command in the Linux build image (#129), the checkout mounted at /src.
# The cargo cache and target dir live in named volumes per architecture (and,
# for the target dir, per toolchain, so a toolchain bump starts clean), so
# builds stay warm across runs and image rebuilds.
#
# Only `cargo fetch` gets a network, and only Cargo.lock's checksummed crates
# come in through it; the command itself runs with --network none and
# CARGO_NET_OFFLINE, so whatever it builds reads only the tree and the cache.
# The container runs unprivileged: no capabilities, no privilege escalation,
# read-only root filesystem; only /src, the volumes and /tmp are writable.
#
# LINUX_PLATFORM picks the architecture: this machine's by default (fast),
# linux/amd64 for what the release ships (emulated on Apple silicon).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"

platform="${LINUX_PLATFORM:-}"
if [[ -z "$platform" ]]; then
    case "$(docker info --format '{{.Architecture}}')" in
    aarch64 | arm64) platform=linux/arm64 ;;
    x86_64 | amd64) platform=linux/amd64 ;;
    *) echo "linux: unknown Docker architecture; set LINUX_PLATFORM" >&2; exit 1 ;;
    esac
fi
arch="${platform#linux/}"
tag="$("$here/build-image.sh" "$platform")"
toolchain="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$repo/rust-toolchain.toml")"

common=(
    --rm --platform "$platform" --user 1000:1000
    --read-only --tmpfs /tmp:exec --cap-drop=ALL --security-opt no-new-privileges
    -v "$repo:/src" -w /src
    -v "neverlight-linux-registry-$arch:/opt/cargo/registry"
    -v "neverlight-linux-git-$arch:/opt/cargo/git"
    -v "neverlight-linux-target-$arch-$toolchain:/opt/target"
    -e HOME=/tmp -e CARGO_TERM_COLOR
    # The checkout belongs to another uid in here.
    -e GIT_CONFIG_COUNT=1 -e GIT_CONFIG_KEY_0=safe.directory -e GIT_CONFIG_VALUE_0=/src
)

docker run "${common[@]}" "$tag" cargo fetch --locked --quiet

tty=()
[[ -t 0 && -t 1 ]] && tty=(-it)
exec docker run "${common[@]}" "${tty[@]}" --network none -e CARGO_NET_OFFLINE=true "$tag" "$@"
