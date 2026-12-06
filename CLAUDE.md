# Claude Context: neverlight-mail (workspace)

## What This Is

One Cargo workspace for a personal, privacy-first JMAP mail client that runs
on Linux (COSMIC + terminal) and macOS/iOS. Every crate here exists to serve
that client. When privacy and strict RFC conformance conflict, privacy wins.

Each crate has its own `CLAUDE.md` with internals. This file covers the
workspace.

## Layout

```
Cargo.toml              virtual workspace (resolver 2), one Cargo.lock
justfile                check / fmt / clippy / test; delegates to app justfiles
docs/code-conventions.md   THE conventions doc (Rust + Swift). You must follow it.
crates/
  core/                 neverlight-mail-core: headless JMAP engine (sync, cache, send, push, config)
  oauth/                neverlight-mail-oauth: OAuth discovery/registration/PKCE flow
  html-safe-md/         neverlight-mail-html-safe-md: untrusted HTML -> safe markdown
apps/
  cosmic/               neverlight-mail: COSMIC desktop client
  tui/                  neverlight-mail-tui: ratatui terminal client
  macos/                SwiftUI app (macOS + iOS) + Xcode project (xcodegen)
    neverlight-mail-ffi/   swift-bridge FFI crate, a workspace member
```

Dependency flow: `html-safe-md`, `oauth` -> `core` -> the three frontends
(`oauth` is also used directly by each frontend).

## Working Rules

- **Change an API and its consumers in the same commit.** That's why this is
  one repo. After touching `crates/*`, build the whole workspace, not just the
  crate.
- **Internal deps use `workspace = true`.** Paths live once, in the root
  `[workspace.dependencies]`. Never add `path = "../..."` deps in member
  manifests.
- **Nothing is published.** Every crate has `publish = false`. Don't
  propose crates.io releases to fix CI or dependency problems.
- **Lockfile:** one `Cargo.lock` at the root, committed. CI builds with
  `--locked`. Bump dependencies deliberately, not as a side effect.
- **Conventions:** `docs/code-conventions.md` (warnings are errors, enums over
  boolean flags, `let-else`, no `#[allow(...)]` without discussion).

## Build & Check

```sh
just check          # fmt --check, clippy -D warnings, tests (workspace minus FFI); same as Linux CI
just test-ffi       # FFI crate unit tests
just mac build      # FFI release build -> copy .a + Swift bindings -> xcodegen
just mac xcode-build-debug
just cosmic run
just tui run
```

- Build output for every crate, including the FFI static lib, lands in
  the root `target/`. `apps/macos/justfile` reads it via `target_dir`.
- The Xcode project is generated (`apps/macos/NeverlightMail/project.yml`);
  never edit `.xcodeproj` by hand.

## CI

- `.github/workflows/linux.yml`: build/test/clippy for the workspace,
  excluding `neverlight-mail-ffi`. Runs on every push/PR.
- `.github/workflows/apple.yml`: macOS app build + unit tests and iOS
  simulator build, on the `xcode-27` runner with Xcode pinned through
  `DEVELOPER_DIR`. Runs only when `crates/**`, `apps/macos/**` or the
  manifests change. Hosted runners have no Apple account, so CI sets
  `XCODE_SIGNING=CODE_SIGNING_ALLOWED=NO` (read by `apps/macos/justfile`).
  Run the same thing locally with
  `XCODE_SIGNING=CODE_SIGNING_ALLOWED=NO just mac xcode-test-debug`.

## History

Assembled on 2026-12-06 from six repos (`neverlight-mail-core`,
`-oauth`, `-html-safe-md`, `-tui`, `-macos`, and this one). Full history is
kept; old tags are prefixed (`core-v0.0.6`, `macos-…`). `git log -- crates/core`
works as expected. The old repos are archived on GitHub.
