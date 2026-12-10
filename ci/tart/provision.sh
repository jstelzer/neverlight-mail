#!/bin/bash
# Runs inside the VM while build-image.sh builds the CI image, as `admin`,
# from an export of the commit the image is for at ~/nl-warm.
#
# Installs the pinned toolchain and runner, then runs `just all` once: that
# proves the image can do the job, and leaves every dependency compiled in
# ~/nl-target, which jobs reuse through CARGO_TARGET_DIR. Only code from that
# commit (main, which passed its checks) is built here; a PR never writes to
# the image, since each job's VM is deleted.
set -euo pipefail

cd ~/nl-warm
. ci/tart/pins.env
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fetch() { # url sha256 dest
    curl -sSfL --retry 3 -o "$3" "$1"
    echo "$2  $3" | shasum -a 256 -c - >/dev/null
}

echo "== rustup $RUSTUP_VERSION + toolchain from rust-toolchain.toml"
fetch "https://static.rust-lang.org/rustup/archive/$RUSTUP_VERSION/aarch64-apple-darwin/rustup-init" \
    "$RUSTUP_SHA256" "$work/rustup-init"
chmod +x "$work/rustup-init"
"$work/rustup-init" -y --no-modify-path --profile minimal --default-toolchain none
export PATH="$HOME/.cargo/bin:$PATH"
rustup toolchain install
rustup target add aarch64-apple-ios aarch64-apple-ios-sim

echo "== mise $MISE_VERSION + tools from mise.lock"
mkdir -p ~/.local/bin
fetch "https://github.com/jdx/mise/releases/download/v$MISE_VERSION/mise-v$MISE_VERSION-macos-arm64" \
    "$MISE_SHA256" ~/.local/bin/mise
chmod +x ~/.local/bin/mise
export PATH="$HOME/.local/bin:$PATH"
mise trust mise.toml
mise install

echo "== GitHub runner $RUNNER_VERSION"
fetch "https://github.com/actions/runner/releases/download/v$RUNNER_VERSION/actions-runner-osx-arm64-$RUNNER_VERSION.tar.gz" \
    "$RUNNER_SHA256" "$work/runner.tar.gz"
rm -rf ~/actions-runner
mkdir ~/actions-runner
tar -xzf "$work/runner.tar.gz" -C ~/actions-runner
# The runner reads these at start: PATH and environment for every job.
echo "$HOME/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin" \
    > ~/actions-runner/.path
printf 'CARGO_TARGET_DIR=%s\nLANG=en_US.UTF-8\n' "$HOME/nl-target" > ~/actions-runner/.env

echo "== just all (warms ~/nl-target)"
export CARGO_TARGET_DIR="$HOME/nl-target"
export DEVELOPER_DIR=/Applications/Xcode_27.2.app/Contents/Developer
export XCODE_SIGNING="CODE_SIGNING_ALLOWED=NO COMPILER_INDEX_STORE_ENABLE=NO"
mise exec -- just all

# The FFI build script writes the Swift bindings into the source tree
# (neverlight-mail-ffi/generated), not target/. Left warm, Cargo could skip it
# in a job's checkout and the bindings would be missing. Drop that crate's
# macOS output: its build runs first in `just all` and writes the bindings
# (seconds; the dependencies stay warm).
cargo clean -p neverlight-mail-ffi

# Jobs check out their own commit; keep only the compiled output.
cd ~
rm -rf ~/nl-warm
echo "== provisioned"
