# Security

Neverlight Mail is a personal project maintained by one person. It reads
untrusted mail and holds credentials for a mail account, so security reports
are welcome and taken seriously.

## Reporting a vulnerability

Report it privately through GitHub:
[Security → Report a vulnerability](https://github.com/jstelzer/neverlight-mail/security/advisories/new).
Don't open a public issue for it.

Include what you can of: the affected client or crate, the version or commit,
how to reproduce it, and what an attacker gains.

## Scope

In scope:

- **The clients:** the COSMIC, terminal and Apple apps, and the shared engine
  (`crates/core`): sync, the local cache, sending, push, and how config and
  credentials are stored.
- **The OAuth flow** (`crates/oauth`): discovery, dynamic client
  registration, PKCE, token handling.
- **HTML rendering** (`crates/html-safe-md`): anything that gets a message to
  load a remote resource, run script, or leak that it was opened, or that
  crashes or stalls rendering. The hostile-mail corpus
  (`crates/html-safe-md/tests/fixtures/hostile/`) is where a reproduction
  ends up once it's fixed.
- **Release artifacts:** the Linux tarball, the macOS DMG and the iOS build,
  and how they're signed, attested and published (`.github/workflows/release.yml`).

Out of scope: bugs in the mail servers themselves (Fastmail, Stalwart, Cyrus,
Apache James), and in third-party dependencies unless this project uses them
unsafely; report those upstream. Dependency advisories are already tracked by
`just check-security` (cargo-deny) in CI.

## What to expect

- An acknowledgement within a week.
- Fixes go into the latest release only; older releases aren't patched.
- Once a fix ships, a GitHub security advisory describes it and credits you,
  unless you'd rather not be named.

There's no bug bounty.

## Verifying what you run

Every release artifact has a SHA-256 checksum. Releases after v0.2.0 also
carry a build provenance attestation and CycloneDX SBOMs. See
[Verifying a release](README.md#verifying-a-release).
