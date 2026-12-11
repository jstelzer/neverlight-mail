# Contributing

Neverlight Mail is a personal client; issues and pull requests are welcome,
but it isn't trying to be everyone's mail client. For anything larger than a
fix, open an issue first. Security problems go through [SECURITY.md](SECURITY.md),
not issues.

## Setup

Requires [rustup](https://rustup.rs), [mise](https://mise.jdx.dev) and, for
the interop suites, Docker with Compose. The macOS app also needs Xcode.

```sh
mise install    # just, jq, cargo-deny, cargo-cyclonedx (+ xcodegen, ripgrep on macOS), all pinned in mise.lock
just all        # everything this machine can build and test: what CI runs
```

`rust-toolchain.toml` pins the Rust version; rustup installs it on the first
cargo run.

## Checks

| Recipe | What it runs |
|---|---|
| `just all` | everything below that this host supports, plus the macOS app and FFI on macOS |
| `just check` | file sizes, crate boundaries, `fmt --check`, clippy with warnings as errors, workspace tests |
| `just check-architecture` | the crate boundaries and code rules in [docs/architecture.md](docs/architecture.md) |
| `just test-stalwart` | the core integration suites against a throwaway Stalwart server in Docker |
| `just test-interop` | the same against Stalwart, Cyrus and Apache James, one after another |
| `just check-security` | cargo-deny: advisories, licenses, bans, sources (needs network) |

CI runs these same recipes, with the same pinned toolchain and tools, so a
failing check reproduces locally with the recipe it names:

- **Linux** and **Apple:** `just all`.
- **Interop:** `just test-stalwart`, `just test-cyrus`, `just test-james`.
- **Security:** `just check-security`, and GitHub's dependency review on PRs.

## Pull requests

- `main` takes PRs only, and merges once every check passes.
- Change an API and its callers in the same commit; after touching `crates/*`,
  build the whole workspace.
- Dependencies are bumped deliberately, never as a side effect: `Cargo.lock`
  and `mise.lock` are committed, and CI builds with `--locked`.
- The generated FFI bindings (`apps/macos/neverlight-mail-ffi/generated/`)
  and Xcode project are build output: regenerate them (`just mac build`)
  rather than editing them.
- Dependencies must be compatible with the project's MIT OR Apache-2.0
  license; GPL and LGPL crates fail `just check-security`.

## Code

Follow [docs/code-conventions.md](docs/code-conventions.md): warnings are
errors, state as enums rather than boolean flags, `let-else`, and no
`#[allow(...)]` without discussion. Each crate's `CLAUDE.md` describes its
internals.
