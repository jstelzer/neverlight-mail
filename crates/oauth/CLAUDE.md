# Claude Context: neverlight-mail-oauth

**Last Updated:** 2026-03-13

## What This Is

Provider-agnostic OAuth 2.0 library for public mail clients. Implements draft-ietf-mailmaint-oauth-public (RFC 9728, 8414, 7591, 7636, 6749).

No opinions about JMAP, IMAP, or any specific mail protocol. Consumers supply their own scope, app identity, and protected-resource URL.

Licensed MIT/Apache-2.0.

## Read First

- `docs/code-conventions.md` (repo root) — Code style, state modeling, error handling. **Follow this.**
- The Rust Book: https://doc.rust-lang.org/book/

## Crate Structure

```
crates/oauth/
├── Cargo.toml
├── CLAUDE.md              — This file
├── README.md              — Usage docs and examples
└── src/
    ├── lib.rs             — Crate root, module declarations + re-exports
    ├── types.rs           — AppInfo, OAuthMetadata, TokenSet, OAuthError (Token: the RFC 6749 §5.2 refusal), ClientRegistration
    ├── discovery.rs       — RFC 9728 + RFC 8414 metadata discovery chain
    ├── registration.rs    — RFC 7591 dynamic client registration
    ├── pkce.rs            — RFC 7636 S256 code verifier + challenge
    ├── exchange.rs        — RFC 6749 authorization code exchange + token refresh
    ├── callback.rs        — The authorization response: parse it, check state + iss (RFC 9207)
    ├── redirect.rs        — Local HTTP server for desktop/TUI OAuth callbacks
    ├── http.rs            — http_client_builder: where every HTTP client starts
    └── flow.rs            — OAuthFlow state machine orchestrating the full flow
```

## Key Design Decisions

### Provider-agnostic, no protocol opinions

This crate knows nothing about JMAP, IMAP, or any mail protocol. The `resource_url` parameter is just a protected resource endpoint — consumers decide what it points to.

### Scope is a parameter, not a constant

The OAuth scope (e.g. `"urn:ietf:params:oauth:scope:mail"`) is passed by the consumer to `OAuthFlow::discover_and_register()`, `register_client()`, and `refresh_access_token()`. The library never hardcodes a scope.

### No Default for AppInfo

`AppInfo` has no `Default` impl. Consumers must provide all fields explicitly — client name, URI, software ID, version, and redirect URI. This prevents accidental use of another project's branding.

### No GUI dependencies

This crate must never depend on `libcosmic`, `iced`, or any GUI framework.

### No config knowledge

This crate does not read config files or environment variables. It accepts parameters and returns tokens. Config resolution is the consumer's responsibility.

One exception, for tests only: with the `test-ca` feature, `http_client_builder` also trusts the CA in `NEVERLIGHT_MAIL_TEST_CA_PEM` (`just test-stalwart`'s throwaway server). Without the feature that code isn't compiled; shipped builds never enable it.

### One place to check a redirect

Every sign-in checks its redirect with `accept_redirect`: the desktop flow (`OAuthFlow::authorize`, after the loopback listener has ignored callbacks for any other `state`) and the macOS/iOS app (`ffi_oauth_complete`, which gets the callback URL from Swift). It checks `state`, then `iss` against the issuer the sign-in started with (required when the server's metadata says it sends it; Fastmail and Stalwart do), then turns the server's error into `OAuthError::Authorization`. Don't parse a callback anywhere else.

### One place to build HTTP clients

Every HTTP client in the workspace (this crate and core) starts from `http_client_builder()`, so TLS trust and redirects are decided in one place. Don't call `reqwest::Client::builder()` or `Client::new()` directly.

### HTTP redirects never carry a secret off the server

reqwest's default follows up to 10 redirects anywhere. It drops `Authorization` when one leaves the origin, and nothing else: a **307 or 308 sends the request body again, to the new location**. On the token endpoint that body is the authorization code and PKCE verifier, or the **refresh token**, sent in the background on every refresh with no user present. The answer from the other site is taken as the server's, too. So:

| Requests | Redirects followed |
|---|---|
| Token endpoint (`exchange.rs`), registration (`registration.rs`), metadata discovery (`discovery.rs`) | none: a redirect is an error, `OAuthError::Redirected { to }` (the origin only) |
| Everything else from `http_client_builder()` (core's JMAP calls, blobs, push, session) | within the first request's origin (scheme, host, port) only |

A redirect that isn't followed comes back to the caller as the 3xx; `redirect_target` names its origin, never its path or query. Core reads a redirected refresh as `RetryLater` (usually a captive portal), not as a revoked sign-in.

**What the standards say (checked 2026-12-12):** draft-ietf-mailmaint-oauth-public-08 §3.1 requires this for metadata ("Clients MUST NOT follow HTTP redirects when fetching the metadata; a redirect MUST be treated the same as an error response"). Nothing covers the token or registration endpoints: not that draft, RFC 6749 (§3.2 requires POST and TLS only), RFC 7591, RFC 8414, or RFC 9700. RFC 9700 §4.12 is the 307 problem from the other side: it forbids an *authorization server* from 307-redirecting the user's browser after a credentials POST, not a *client* following a 307 on the back channel. This crate applies the draft's metadata rule to the token and registration endpoints too.

## Dependencies

| Crate            | Purpose                                    |
|------------------|--------------------------------------------|
| reqwest          | HTTP transport (metadata, registration, token exchange) |
| serde/serde_json | JSON serialization for OAuth payloads      |
| sha2             | PKCE S256 code challenge                   |
| base64           | PKCE base64url encoding                    |
| rand             | Code verifier + state generation           |
| tokio            | Async runtime (TCP listener for redirects) |
| open             | Open authorization URL in system browser   |
| log              | Logging                                    |
| thiserror        | Error type derivation                      |

## Testing

```bash
cargo test -p neverlight-mail-oauth
```

Tests are unit tests only — PKCE vectors, URL parsing, redirect callback parsing, HTML escaping, and HTTP redirects against a recording server on 127.0.0.1 (`test_server.rs`, `http_tests.rs`). No network access required.

## What to Avoid

- Adding any GUI dependency
- Hardcoding scopes, app names, or provider-specific behavior
- Adding config file or keyring logic — that belongs in consumers
- Nested `if let` trees — see `docs/code-conventions.md` (repo root)
- Boolean flags to represent states — use enums with context
