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
  html-safe-md/         neverlight-mail-html-safe-md: untrusted HTML -> safe markdown; the original HTML made ready for a webview
  html-view/            neverlight-mail-html-view: the protocol to the HTML view helper (a platform web engine in its own program) and the client side
  test-support/         neverlight-mail-test-support: core's integration-test helpers (dev-dependency)
apps/
  cosmic/               neverlight-mail: COSMIC desktop client
  tui/                  neverlight-mail-tui: ratatui terminal client
  html-view-wpe/        nl-html-view on Linux: the HTML view helper, WPE WebKit via PyGObject (uv, ruff)
  macos/                SwiftUI app (macOS + iOS) + Xcode project (xcodegen)
    neverlight-mail-ffi/   swift-bridge FFI crate, a workspace member
  push-relay/           the APNs relay for iOS push (#311): a Cloudflare Worker at apn.neverlight.com, plain JS, no deps
```

Dependency flow: `html-safe-md`, `oauth` -> `core` -> the three frontends
(`oauth` is also used directly by each frontend). `html-view` depends on no
workspace crate and is used by the frontends only. `test-support` depends on
`core` and is only `core`'s dev-dependency.

## Working Rules

- **`main` takes PRs only.** A ruleset rejects direct pushes, with no
  bypass. Work on a branch and open a PR; it merges once every workflow's
  checks pass: Linux and macOS `just all`, Interop (Stalwart, Cyrus, James) and
  Security (`just check-security`, `Dependency review`).
- **Change an API and its consumers in the same commit.** That's why this is
  one repo. After touching `crates/*`, build the whole workspace, not just the
  crate.
- **Crate boundaries are checked** (`just check-architecture`, in `just
  check`). Each member's `deny.toml` lists crates its own dependency tree must
  not contain: UI crates in `core` and `oauth`, HTTP clients in
  `html-safe-md`, web engines in `html-view`, `keyring` and `dirs` in `oauth`, and anything against the
  dependency flow above. A new member needs one. Code rules: HTTP clients only
  through `http_client_builder()`, no sockets in `html-safe-md`, the store
  reads rows by column name, never position (#159), server rows and state
  tokens written only through a checked `state_base::Current`, refresh
  tokens written only by a sign-in, an account's removal and `oauth_refresh`
  (#279), every async FFI function's body run through `guarded()` (a panic
  fails the call instead of leaving Swift waiting, #283), no lint
  suppression outside the recipe's exception list.
- **Internal deps use `workspace = true`.** Paths live once, in the root
  `[workspace.dependencies]`. Never add `path = "../..."` deps in member
  manifests.
- **Nothing is published.** Every crate has `publish = false`. Don't
  propose crates.io releases to fix CI or dependency problems.
- **Lockfile:** one `Cargo.lock` at the root, committed. CI builds with
  `--locked`. Bump dependencies deliberately, not as a side effect.
- **Conventions:** `docs/code-conventions.md` (warnings are errors, enums over
  boolean flags, `let-else`, no `#[allow(...)]` without discussion).

## Toolchain

- **Rust:** `rust-toolchain.toml` pins the exact version (with clippy and
  rustfmt); rustup applies it to every cargo invocation. Bump it deliberately,
  because a new stable can bring clippy lints that fail `-D warnings`. iOS
  targets aren't listed (Linux doesn't need them); add them with
  `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`.
- **Tools:** `mise.toml` + `mise.lock` pin `just`, `jq` (the interop
  recipes), `node` (the push relay's tests), `cargo-deny` and `osv-scanner` (`check-security`), and `uv` and `ruff` (the Linux
  HTML view helper), plus (macOS only)
  `xcodegen` and `ripgrep` (the macOS justfile pipes xcodebuild through
  `rg`). The interop recipes also need Docker with Compose. Run `mise install`. Bump with `mise lock --platform
  linux-x64,linux-arm64,macos-arm64` after editing `mise.toml` (linux-arm64
  is the Linux container on Apple silicon).
- **Machine-specific:** `mise.local.toml` (gitignored), e.g. `[env]
  DEVELOPER_DIR = "/Applications/Xcode-beta.app/Contents/Developer"` when the
  active developer dir is the Command Line Tools.

## Build & Check

```sh
just all            # everything this host can build + test (what CI runs)
just check          # file sizes, Tart export, architecture, fmt --check, clippy -D warnings, workspace tests (minus FFI), ruff on the Linux HTML view helper, the push relay's tests
just test-wpe       # the Linux HTML view helper's tests (needs WPE WebKit 2.0: abyss, not CI)
just tla Drafts     # model-check a TLA+ model (crates/core/tla) by hand; never in CI (#298): needs Java and tla2tools.jar
just check-architecture # crate boundaries (each member's deny.toml) and code rules (#32)
just clippy-ffi     # FFI crate clippy -D warnings (macOS; part of `just all`)
just mac lint       # swift-format check of the Swift sources (macOS; part of `just all`); `just mac fmt` fixes
just test-ffi       # FFI crate unit tests
just test-stalwart  # core integration tests (incl. OAuth sign-in) against a throwaway Stalwart over HTTPS (Docker Compose)
just test-cyrus     # the same suites (minus OAuth and the vacation response, off in its image) against a throwaway Cyrus, the server Fastmail runs on (Docker Compose)
just test-james     # the same suites (minus OAuth and James's known differences) against a throwaway Apache James (Docker Compose; amd64, emulated on Apple silicon)
just test-interop   # all three, one after the other (what the Interop workflow runs)
just test-fastmail  # the same suites against Fastmail as two test users (1Password or env tokens; the Fastmail workflow)
just relay-test     # the APNs relay's tests (Node; part of `just check`)
just relay-deploy   # deploy the relay to Cloudflare (CLOUDFLARE_API_TOKEN, CLOUDFLARE_ACCOUNT_ID)
just check-security # cargo deny: advisories, licenses, bans, sources (deny.toml); osv-scanner on the Linux HTML view helper's uv.lock (needs network)
just linux just check   # the Linux checks (COSMIC included) in a container, from macOS too
just linux-shell    # a shell in it; `just linux <cmd>` runs any command there
just linux-install  # build the release tarball in it and install that on a Linux desktop box (default abyss), which doesn't build
just mac build      # FFI release build -> copy .a + Swift bindings -> xcodegen
just mac xcode-build-debug
just cosmic run
just tui run
```

- **Linux container (#129, `ci/linux/`):** Ubuntu 24.04 (the release's
  glibc floor) with the pinned toolchain and tools; apt reads a dated
  snapshot of the archive, and every input is pinned in `ci/linux/pins.env`.
  The image tag is a hash of its inputs, so a pin, toolchain or `mise.lock`
  change builds a new one. The image holds no source or build output: the
  checkout is mounted, and the cargo cache and target dir are named volumes
  (`neverlight-linux-*`; the target volume is per toolchain, so a bump starts
  clean). Commands run with no network (only `cargo fetch` gets one),
  unprivileged, on a read-only root. This Mac's architecture by default;
  `LINUX_PLATFORM=linux/amd64` for what the release ships (emulated, slower).
  It's for iteration and pre-tag checks: published artifacts still come
  from `release.yml`, which attests them. `just linux-clean` deletes it all.
- Build output for every crate, including the FFI static lib, lands in
  the root `target/`. The Xcode project links the FFI library there,
  nothing copied (`project.yml`'s `FFI_TARGET_DIR`; `apps/macos/justfile`
  passes `CARGO_TARGET_DIR`'s when it's set).
- The swift-bridge declarations live alone in
  `neverlight-mail-ffi/src/bridge/declarations/`, one bridge per file
  (`mod.rs`, and `outbox.rs`, which reuses `mod.rs`'s types with
  `already_declared`); `build.rs` generates the Swift/C bindings from those
  files. The macro drops attributes on `mod ffi`, so the one lint exception
  for its generated glue (`#[expect(clippy::unnecessary_cast)]`) sits on
  `mod declarations;` in `bridge/mod.rs`, which covers every file in it.
- The generated bindings are committed (`neverlight-mail-ffi/generated/`, #33),
  so an FFI change shows in its PR as Swift and C. Any FFI build rewrites them;
  commit them with the `declarations/` change. `just all` fails on macOS if
  they differ from what's committed.
- The Xcode project is generated (`apps/macos/NeverlightMail/project.yml`);
  never edit `.xcodeproj` by hand.

## CI

The Linux and Apple workflows run `just all`, the same entry point you use
locally: everything the host can build and test. Interop runs the
integration suites against each test server.

Every job installs Rust with `rustup toolchain install` (from
`rust-toolchain.toml`) and tools with `jdx/mise-action` (from `mise.lock`).
Only `main` saves the Rust cache (`save-if`); PRs restore it. Per-PR saves
overflowed the repo's 10 GB cache and evicted the macOS one (#45). A new push
to a PR cancels its running checks.

- `.github/workflows/linux.yml` (ubuntu-24.04): the Rust workspace (fmt,
  clippy `-D warnings`, tests). Apple targets are reported as skipped.
- `.github/workflows/interop.yml` (ubuntu-24.04; pushes, PRs, weekly): one
  job per test server (`stalwart`, `cyrus`, `james`), each running `just
  test-<server>`: the core integration suites against a throwaway server in
  Docker, no secrets. `just test-interop` runs them all locally.
- `.github/workflows/fastmail.yml` (ubuntu-24.04; weekly, on demand, and
  PRs that change it): `just test-fastmail`, the same suites against
  Fastmail as two test users on our own account (`alice@`/`bob@neverlight.com`),
  with their API tokens as secrets (`NEVERLIGHT_MAIL_ALICE`, `_BOB`), in the
  `fastmail` environment. Not a required check.
- `.github/workflows/security.yml` (ubuntu-24.04; pushes, PRs, weekly):
  `just check-security` (`cargo deny`, and `osv-scanner` on the Linux HTML
  view helper's `uv.lock`: advisories, and licenses against the justfile's
  `wpe_licenses`), and on PRs GitHub's dependency review. `deny.toml`
  is the policy: every exception in it carries its reason. The apps ship as
  MIT OR Apache-2.0, so GPL/LGPL dependencies fail the license check.
- `.github/workflows/release.yml` (v* tags; a manual dry run from main):
  builds, verifies, attests and publishes the release. It doesn't run the
  checks again: its first job (`dist/release-gate.sh`, `just release-gate
  REF`) requires the tagged commit to be on main with every required check
  passed on it (#59). So tag only a commit whose main run went green.
- `.github/workflows/apple.yml` (`xcode-27` runner, or the self-hosted Tart
  runner when the repo variable `APPLE_RUNNER` is set; Xcode pinned through
  `DEVELOPER_DIR`): the Rust workspace built on macOS, plus FFI tests, the
  macOS app (release build + Swift tests under Address Sanitizer), the same
  Swift tests on the iOS simulator (`just mac xcode-test-ios-sim`), and the
  iOS device build. Locally that needs the iOS platform (`xcodebuild
  -downloadPlatform iOS`).
  Hosted runners have no Apple account, so `XCODE_SIGNING` (extra xcodebuild
  settings, read by `apps/macos/justfile`) is `CODE_SIGNING_ALLOWED=NO
  COMPILER_INDEX_STORE_ENABLE=NO`; `just all` defaults to unsigned locally too.

### Self-hosted Tart runner

The Apple job can run on our own Mac in a throwaway Tart VM per job (#49,
`ci/tart/README.md`): a Mac mini used for nothing else (#268), never a
laptop, holding the runner's tokens and no `gh` login. The VM image is built from pinned inputs only
(`ci/tart/pins.env`, `provision.sh`, `rust-toolchain.toml`, `mise.toml`,
`mise.lock`, `Cargo.lock` at main); its name carries their hash, and the runner
service rebuilds it when main changes one. The image has main's dependencies
compiled, so jobs start warm. The release's signed macOS DMG and iOS
TestFlight jobs use it too (#55); `release.yml` also has a manual dry run
(signed, notarized DMG as a run artifact, no TestFlight, nothing published) to
try before tagging. Set `APPLE_RUNNER=neverlight-tart` to use it;
delete the variable when that Mac is off. Fork PRs are routed to GitHub's
runners, but a fork can edit the workflow: the gate is the repo setting that
holds every fork PR's workflows for approval. Check `.github/workflows/`
changes before approving one.
`just tart-image` / `tart-install` / `tart-status` / `tart-uninstall` /
`tart-check` (`tart-check` fails unless softnet, main's image, the tokens and
the pins are all current); the weekly Tart pins workflow flags pins that are
behind. A failed image build is reported (#69): a `tart/image` commit status
and a `tart-image` issue, through an optional second token. `just
tart-export-check` (in `just check`) tests on every PR the step that puts the
source in the image.

## History

Assembled on 2026-12-06 from six repos (`neverlight-mail-core`,
`-oauth`, `-html-safe-md`, `-tui`, `-macos`, and this one). Full history is
kept; old tags are prefixed (`core-v0.0.6`, `macos-…`). `git log -- crates/core`
works as expected. The old repos are archived on GitHub.
