# neverlight-mail workspace
#
# App-specific recipes live with each app:
#   apps/cosmic/justfile  (install, icons)   -> just cosmic <recipe>
#   apps/tui/justfile                        -> just tui <recipe>
#   apps/macos/justfile   (FFI, Xcode, iOS)  -> just mac <recipe>

default: check

# Linux: the whole Rust workspace. macOS: that, plus the FFI crate, the macOS
# app (release build + Swift tests) and iOS (simulator + device). Apple builds
# are unsigned unless XCODE_SIGNING is set. CI runs exactly this on each runner.
# Build and test every target this host can build (what CI runs)
all: check apple

# fmt check, clippy (warnings are errors), workspace tests
check: fmt clippy test

fmt:
    cargo fmt --all -- --check

fmt-fix:
    cargo fmt --all

clippy:
    cargo clippy --locked --workspace --exclude neverlight-mail-ffi --all-targets -- -D warnings

test:
    cargo test --locked --workspace --exclude neverlight-mail-ffi

# Clippy for the FFI crate (warnings are errors); part of `apple`
clippy-ffi:
    cargo clippy --locked -p neverlight-mail-ffi --all-targets -- -D warnings

# Unit tests only for the FFI crate (Swift side: just mac xcode-test-debug)
test-ffi:
    cargo test --locked -p neverlight-mail-ffi

# Core integration tests against a real JMAP server. Credentials come from
# NEVERLIGHT_MAIL_JMAP_TOKEN / NEVERLIGHT_MAIL_USER if set, else from 1Password
# (`op`). Sending tests also need NEVERLIGHT_MAIL_TEST_SEND=true.
test-integration *args:
    #!/usr/bin/env bash
    set -euo pipefail
    from_1password() {
        command -v op >/dev/null || { echo "error: $1 not set and the 1Password CLI (op) isn't installed" >&2; exit 1; }
        op read "$2"
    }
    if [ -z "${NEVERLIGHT_MAIL_JMAP_TOKEN:-}" ]; then
        NEVERLIGHT_MAIL_JMAP_TOKEN="$(from_1password NEVERLIGHT_MAIL_JMAP_TOKEN op://Private/fastmail/jmap_token)"
    fi
    if [ -z "${NEVERLIGHT_MAIL_USER:-}" ]; then
        NEVERLIGHT_MAIL_USER="$(from_1password NEVERLIGHT_MAIL_USER op://Private/fastmail/username)"
    fi
    export NEVERLIGHT_MAIL_JMAP_TOKEN NEVERLIGHT_MAIL_USER
    exec cargo test -p neverlight-mail-core --test mailbox_query_body --test flags_move_delete --test sync_push_search --test send_identity --test threads_paging {{args}}

cosmic *args:
    just -f apps/cosmic/justfile {{args}}

tui *args:
    just -f apps/tui/justfile {{args}}

mac *args:
    just -f apps/macos/justfile {{args}}

# Apple targets (macOS hosts only)
[macos]
apple: apple-preflight clippy-ffi test-ffi
    #!/usr/bin/env bash
    set -euo pipefail
    export XCODE_SIGNING="${XCODE_SIGNING-CODE_SIGNING_ALLOWED=NO}"
    for recipe in xcode-build xcode-test-debug xcode-build-ios-sim xcode-build-ios; do
        echo "==> just mac $recipe"
        just -f apps/macos/justfile "$recipe"
    done
    echo "✓ Apple targets: macOS app (release + tests), iOS simulator, iOS device"

[linux]
apple:
    @echo "Skipping Apple targets (FFI, macOS app, iOS): not a macOS host"

[private]
[macos]
apple-preflight:
    #!/usr/bin/env bash
    set -euo pipefail
    if ! xcodebuild -version >/dev/null 2>&1; then
        echo "xcodebuild needs full Xcode, but the active developer dir is: $(xcode-select -p)" >&2
        echo "Fix: set DEVELOPER_DIR=/Applications/<Xcode>.app/Contents/Developer in mise.local.toml [env] (or sudo xcode-select -s ...)" >&2
        exit 1
    fi
    missing=$(comm -23 <(printf '%s\n' aarch64-apple-ios aarch64-apple-ios-sim) <(rustup target list --installed | sort))
    if [ -n "$missing" ]; then
        echo "Missing Rust targets: $missing" >&2
        echo "Fix: rustup target add $missing" >&2
        exit 1
    fi
    for tool in xcodegen rg; do
        command -v "$tool" >/dev/null || { echo "Missing tool: $tool (run: mise install)" >&2; exit 1; }
    done
    echo "Xcode: $(xcodebuild -version | head -1)"
