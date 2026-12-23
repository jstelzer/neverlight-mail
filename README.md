# Neverlight Mail

[![Linux](https://github.com/jstelzer/neverlight-mail/actions/workflows/linux.yml/badge.svg?branch=main)](https://github.com/jstelzer/neverlight-mail/actions/workflows/linux.yml)
[![Apple](https://github.com/jstelzer/neverlight-mail/actions/workflows/apple.yml/badge.svg?branch=main)](https://github.com/jstelzer/neverlight-mail/actions/workflows/apple.yml)
[![Interop](https://github.com/jstelzer/neverlight-mail/actions/workflows/interop.yml/badge.svg?branch=main)](https://github.com/jstelzer/neverlight-mail/actions/workflows/interop.yml)
[![Release](https://img.shields.io/github/v/release/jstelzer/neverlight-mail)](https://github.com/jstelzer/neverlight-mail/releases/latest)

A personal, privacy-first JMAP mail client for the terminal, COSMIC, macOS
and iOS.

> **Opening a message contacts no one.**
>
> No remote images, no tracking pixels, no scripts, no read receipts, no
> telemetry. Where privacy and strict RFC conformance conflict, privacy wins.

## Privacy

What the clients promise, and what holds them to it:

- **Mail is shown as text, never as a web page.** HTML is converted to
  markdown by [html-safe-md](crates/html-safe-md): images, CSS, frames,
  scripts and forms are dropped, links keep their targets and open only when
  you click them. A corpus of hostile mail (remote images in every form,
  CSS, SVG, markup that mutates when reparsed, encoded URLs) is tested
  against it on every change (`crates/html-safe-md/tests/hostile.rs`).
- **The renderer can't reach the network.** html-safe-md has no HTTP client
  and opens no sockets; `just check-architecture` fails the build if either
  changes.
- **The only server is yours.** Every connection goes through one HTTP client
  builder, to your account's JMAP server and its sign-in endpoints. No
  avatars, no favicons, no link previews, no analytics. The one exception is
  opt-in: push notifications on macOS and iOS, off until you turn them on,
  go through a relay that carries only ciphertext it can't read and keeps
  nothing; see [Push notifications](docs/push-notifications.md). The other
  is update checks in the macOS app, also off until you turn them on
  (Settings → Updates): once a day it asks GitHub for the latest release's
  `appcast.xml`, which tells GitHub your address and the app's version, and
  nothing else. Check for Updates… in the app menu asks only when you do.
- **Senders learn nothing from your reading.** No read receipts, no remote
  content, nothing loaded when a message opens. The exception is yours to
  make: a sender you trust "with remote content" (one exact address, and only
  when your own mail server confirmed it sent the message); see
  [Trusted senders](docs/trusted-senders.md).
- **Secrets never touch the disk in clear text.** Tokens and passwords live
  in the system keychain. If it can't take one, it's kept in memory until
  the app quits, never in a file, and you sign in again next time. The
  config file and its directory are readable by you alone.
- **Releases are verifiable.** Every artifact carries build provenance and an
  SBOM; see [Verifying a release](#verifying-a-release).

JMAP only: no IMAP, no SMTP. Sending goes through `EmailSubmission/set`, push
through EventSource.

## Clients

| App | Platform | Docs |
|-----|----------|------|
| [COSMIC desktop](apps/cosmic) | Linux (COSMIC) | [README](apps/cosmic/README.md) |
| [Terminal](apps/tui) | Linux, macOS | [README](apps/tui/README.md) |
| [Native Apple](apps/macos) | macOS, iOS | [README](apps/macos/README.md) |

All three share one engine and the same config and credential handling. The
terminal client keeps accounts of its own, apart from the desktop app on the
same machine.

The release's Linux tarball installs the COSMIC and terminal clients; the
macOS DMG holds the app, which carries the terminal client too (link it onto
your `PATH`: [apps/tui](apps/tui/README.md#installing)).

## Crates

| Crate | Purpose |
|-------|---------|
| [neverlight-mail-core](crates/core) | Headless JMAP engine: sync, SQLite cache, send, push, config |
| [neverlight-mail-oauth](crates/oauth) | OAuth 2.0 for native public clients (discovery, dynamic registration, PKCE) |
| [neverlight-mail-html-safe-md](crates/html-safe-md) | Untrusted HTML to safe markdown: no remote fetches, no scripts, no tracking pixels |

None of them are published to crates.io. [docs/architecture.md](docs/architecture.md)
has the crate graph and the boundaries `just check-architecture` enforces.

## Building

Requires [rustup](https://rustup.rs) and [mise](https://mise.jdx.dev). The
Rust toolchain is pinned in `rust-toolchain.toml`; `just`, and on macOS
`xcodegen`, `ripgrep` and `jq`, are pinned in `mise.toml` / `mise.lock`. The
macOS app also needs Xcode.

```sh
mise install          # pinned dev tools (rustup picks up the toolchain on first cargo run)
just all              # everything this machine can build and test (what CI runs)
just cosmic run       # COSMIC client (Linux; see apps/cosmic for system packages)
just tui run          # terminal client
just mac build        # Rust FFI + Swift bindings + Xcode project
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the checks and how CI runs them.

## Optional runtime dependencies

**Show original** (a message's own HTML, as its sender made it, in a
locked-down web view) needs the HTML view helper, `nl-html-view`. The macOS
app has it inside. On Linux it's [apps/html-view-wpe](apps/html-view-wpe), WPE
WebKit through PyGObject, and it needs:

- **WPE WebKit with the 2.0 API** (Arch: `wpewebkit`). Ubuntu 24.04 doesn't
  ship the 2.0 API.
- **[uv](https://docs.astral.sh/uv/).** The helper's launcher makes its venv
  from `uv.lock` the first time it runs (fetching Python 3.14 if the system
  has none), in `~/.cache/neverlight-mail/nl-html-view/`.
- **What PyGObject builds against:** a C compiler, `pkg-config`, and GLib's and
  cairo's development files (Arch: `base-devel`, `glib2`, `cairo`).

The Linux release tarball's `install.sh` installs it with the clients: its
files in `~/.local/share/neverlight-mail/html-view`, and
`~/.local/bin/nl-html-view` linked to its launcher. From a checkout, link the
launcher yourself: `ln -s "$PWD/apps/html-view-wpe/nl-html-view"
~/.local/bin/`. The COSMIC and terminal clients find it there (or beside
their own binary). COSMIC shows the original in a window; the terminal client
in a window on a desktop session, or inline in terminals that draw images,
ssh included. Without it, messages are shown Safe only, as text.

## Server interoperability

The core's integration suites run in CI against throwaway Stalwart, Cyrus and
Apache James servers, and by hand against Fastmail:

| Suite | Stalwart | Cyrus | Apache James | Fastmail |
|---|---|---|---|---|
| mailboxes, query, bodies | ✅ | ✅ | ✅ | ✅ |
| flags, move, delete | ✅ | ✅ | ✅, 1 skipped | ✅ |
| sync, push, search | ✅ | ✅ | ✅ | ✅ |
| threads, paging | ✅ | ✅ | ✅ | ✅ |
| send, identities | ✅ | ✅ | ✅ | ✅ |
| drafts (real send) | ✅ | ✅ | ✅, delivery not checked | ✅ |
| outbox (real send) | ✅ | ✅ | ✅ | ✅ |
| OAuth sign-in | ✅ | n/a | n/a | discovery only |

[crates/core/docs/interop.md](crates/core/docs/interop.md) explains each
exception and how the servers differ.

## Verifying a release

[Releases](https://github.com/jstelzer/neverlight-mail/releases) carry a Linux
tarball and a macOS DMG, each with a `.sha256` file. Check the download:

```sh
sha256sum -c neverlight-mail-vX.Y.Z-linux-x86_64.tar.gz.sha256    # Linux
shasum -a 256 -c NeverlightMail-vX.Y.Z-macos-arm64.dmg.sha256      # macOS
```

Releases after v0.2.0 are also attested: GitHub records, in its attestation
store and the public Sigstore log, that this repository's release workflow
built the file from a given commit. With the [GitHub CLI](https://cli.github.com):

```sh
gh attestation verify NeverlightMail-vX.Y.Z-macos-arm64.dmg -R jstelzer/neverlight-mail
```

It fails if the file was changed after the build, or was built anywhere
else. Each release also ships CycloneDX SBOMs (`*.cdx.json`) of the Rust
dependencies, one per binary, and for the Linux tarball one of the HTML view
helper's Python dependencies (what its launcher installs from its `uv.lock`),
each attested against its artifact (`--predicate-type
https://cyclonedx.org/bom` shows them).

The DMG and the app inside it are signed with a Developer ID and notarized by
Apple; macOS checks both on first launch, and
`spctl --assess --type open --context context:primary-signature -v <dmg>`
checks the DMG by hand.

The macOS app updates itself through [Sparkle](https://sparkle-project.org),
from the release's `appcast.xml`. The app installs an update only if the feed
and the DMG are both signed with the release's Ed25519 update key (its public
half is in the app's Info.plist, `SUPublicEDKey`) and the app inside is signed
by the same Apple developer team. Sparkle is the app's one Swift package,
pinned by commit in `apps/macos/NeverlightMail/project.yml`; `cargo deny`
doesn't see it, so a bump is reviewed by hand (MIT, with BSD and zlib parts).

Report security problems as described in [SECURITY.md](SECURITY.md).

## License

MIT OR Apache-2.0, per crate (see each crate's `LICENSE*` files).
