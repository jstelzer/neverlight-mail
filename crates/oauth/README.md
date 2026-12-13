# neverlight-mail-oauth

Provider-agnostic OAuth 2.0 library for public mail clients, implementing the [OAuth Profile for Open Public Clients](https://www.ietf.org/archive/id/draft-ietf-mailmaint-oauth-public-08.html) (draft-ietf-mailmaint-oauth-public-08, a mailmaint working group draft, not yet an RFC). What it implements of each requirement, and what it doesn't and why, is the conformance table in `CLAUDE.md`.

Zero GUI dependencies. Built on [reqwest](https://crates.io/crates/reqwest) for HTTP transport.

## Standards

- RFC 9728 — Protected resource metadata discovery
- RFC 8414 — Authorization server metadata discovery
- RFC 7591 — Dynamic client registration
- RFC 7636 — PKCE S256
- RFC 6749 — Authorization code exchange + token refresh
- RFC 8707 — Resource indicators, chosen from the server's `protected_resources`
- RFC 9207 — The `iss` on the authorization response

A server that doesn't follow the profile stops the sign-in before anything secret is sent: an issuer identifier, metadata, or a resource the server doesn't protect fails discovery (`OAuthError::Discovery`), and a registration or token response without what the profile requires fails there.

## HTTP redirects

The token, registration and metadata endpoints are never redirected: a 3xx from them is an error (`OAuthError::Redirected`), not followed. A 307 or 308 resends the request body to the new location, and on the token endpoint that body is the authorization code and PKCE verifier or the refresh token. Other clients built with `http_client_builder()` follow redirects only within the origin they started at. draft-ietf-mailmaint-oauth-public-08 requires this for metadata; RFC 6749, RFC 9700 and the draft are silent about the token and registration endpoints, so this crate applies the same rule there. Details in `CLAUDE.md`.

## Usage

```toml
[dependencies]
neverlight-mail-oauth.workspace = true   # member of the neverlight-mail workspace
```

## Re-exports

Core types are re-exported from the crate root:

```rust
use neverlight_mail_oauth::{
    OAuthFlow, OAuthError, OAuthMetadata,
    AppInfo, ClientRegistration, TokenSet,
    LocalServerRedirect, OAuthRedirectHandler,
    discover_oauth_metadata, exchange_code, refresh_access_token,
    generate_code_verifier, pkce_challenge_s256,
};
```

## Example

```rust
use neverlight_mail_oauth::{AppInfo, OAuthFlow, LocalServerRedirect, ScopeRequest};

let app_info = AppInfo {
    client_name: "My Mail Client".into(),
    client_uri: "https://example.com".into(),
    software_id: "com.example.mail".into(),
    software_version: "0.1.0".into(),
    redirect_uri: handler.redirect_uri(),
};

// Full flow: discover metadata, register client, authorize
let handler = LocalServerRedirect::bind("My Mail Client").await?;
let flow = OAuthFlow::discover_and_register(
    "https://api.fastmail.com/jmap/session",
    &app_info,
    // Required, plus optional scopes for features: kept if granted, dropped
    // if the server won't register them.
    ScopeRequest {
        required: "urn:ietf:params:oauth:scope:mail",
        optional: "urn:ietf:params:jmap:core https://www.fastmail.com/dev/maskedemail",
    },
).await?;
let tokens = flow.authorize(&handler).await?;

// Later: refresh an expired access token.
// The server may omit a new refresh token (RFC 6749 §6) —
// fall back to the one you already have.
let current_refresh = tokens.refresh_token.as_deref()
    .expect("initial grant should include a refresh token");
let refreshed = neverlight_mail_oauth::refresh_access_token(
    flow.token_endpoint(),
    flow.client_id(),
    current_refresh,
    // Ask for what the sign-in was granted, so the refresh can't narrow it.
    ScopeRequest {
        required: "urn:ietf:params:oauth:scope:mail",
        optional: &tokens.scope,
    },
    flow.resource(),
).await?;
let next_refresh = refreshed.refresh_token.as_deref()
    .unwrap_or(current_refresh);
// Store next_refresh before using refreshed.access_token (-08 §6.4), and
// run one refresh at a time per refresh token.

```

## Modules

| Module         | Purpose                                                    |
|----------------|------------------------------------------------------------|
| `discovery`    | RFC 9728 + RFC 8414 metadata discovery chain               |
| `profile`      | The -08 checks: issuer, metadata, resource indicator, scopes |
| `registration` | RFC 7591 dynamic client registration                       |
| `pkce`         | RFC 7636 S256 code challenge generation                    |
| `exchange`     | RFC 6749 authorization code exchange + token refresh       |
| `redirect`     | Local HTTP server for desktop/TUI OAuth callbacks          |
| `flow`         | `OAuthFlow` state machine orchestrating the full flow      |
| `types`        | `AppInfo`, `OAuthMetadata`, `TokenSet`, `OAuthError`, etc. |

## Consumers

- [neverlight-mail-core](../core) — JMAP-native headless email engine

## On AI-Assisted Development

This library was built by a human and a rotating cast of LLMs — primarily
Claude (Anthropic), affectionately referred to as the Chaos Goblins.

Here's what that actually means in practice:

**The human** ([@jstelzer](https://github.com/jstelzer)) drives architecture,
reads the RFCs, makes design calls, and owns every line that ships. He decided
this crate should exist, what it should and shouldn't do, and how the layers
fit together across four repositories and three platforms. He cold-emailed the
spec's co-author to make sure he was reading it right. None of that is
automatable.

**The goblins** accelerate. We draft implementations from spec descriptions,
catch type mismatches across crate boundaries, propagate breaking changes
through consumer code, and occasionally get told "this isn't rocket surgery"
when we overcomplicate things. Fair.

What we *don't* do: make design decisions, choose dependencies, decide what
gets published, or write code the human hasn't reviewed and understood. Every
commit is his. We're the pair programmer that doesn't need coffee but also
doesn't remember yesterday's session.

**Why say this out loud?**

Because "AI-generated code" has become a scare phrase, and "I used AI" has
become a boast, and neither is honest about what the work actually looks like.
The work looks like this: a person who knows what they're building, working
with a tool that's fast at the mechanical parts. The architecture is human. The
velocity is collaborative. The license is open so you can judge the output on
its own merits.

If you're evaluating this code: read it. It either implements the spec
correctly or it doesn't. How it got typed is the least interesting question
you could ask.

## License

MIT OR Apache-2.0
