# neverlight-mail workspace
#
# App-specific recipes live with each app:
#   apps/cosmic/justfile  (install, icons)   -> just cosmic <recipe>
#   apps/tui/justfile                        -> just tui <recipe>
#   apps/macos/justfile   (FFI, Xcode, iOS)  -> just mac <recipe>

default: check

# fmt check, clippy (warnings are errors), tests — what CI runs on Linux
check: fmt clippy test

fmt:
    cargo fmt --all -- --check

fmt-fix:
    cargo fmt --all

clippy:
    cargo clippy --locked --workspace --exclude neverlight-mail-ffi --all-targets -- -D warnings

test:
    cargo test --locked --workspace --exclude neverlight-mail-ffi

# Unit tests only for the FFI crate (Swift side: just mac xcode-test-debug)
test-ffi:
    cargo test --locked -p neverlight-mail-ffi

# Core integration tests against a real JMAP server (needs NEVERLIGHT_MAIL_JMAP_TOKEN + NEVERLIGHT_MAIL_USER)
test-integration:
    cargo test -p neverlight-mail-core --test mailbox_query_body --test flags_move_delete --test sync_push_search --test send_identity

cosmic *args:
    just -f apps/cosmic/justfile {{args}}

tui *args:
    just -f apps/tui/justfile {{args}}

mac *args:
    just -f apps/macos/justfile {{args}}
