# Claude Context: neverlight-mail-oauth

**Last Updated:** 2026-03-13

## What This Is

Provider-agnostic OAuth 2.0 library for public mail clients. Implements draft-ietf-mailmaint-oauth-public-08 (RFC 9728, 8414, 7591, 7636, 6749, 8707, 9207); see "Conformance to -08" below.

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
    ├── types.rs           — AppInfo, OAuthMetadata, TokenSet, OAuthError (Token: the RFC 6749 §5.2 refusal), ClientRegistration,
    │                        ScopeRequest (required + optional scopes, #176)
    ├── discovery.rs       — RFC 9728 + RFC 8414 (then OpenID Connect) metadata discovery chain
    ├── profile.rs         — The -08 checks, no I/O: issuer, metadata, resource indicator,
    │                        loopback redirect URI to register, scopes (profile_tests.rs)
    ├── registration.rs    — RFC 7591 dynamic client registration
    ├── pkce.rs            — RFC 7636 S256 code verifier + challenge
    ├── exchange.rs        — RFC 6749 authorization code exchange + token refresh
    ├── callback.rs        — The authorization response: parse it, check state + iss (RFC 9207)
    ├── redirect.rs        — Local HTTP server for desktop/TUI OAuth callbacks
    ├── http.rs            — http_client_builder: where every HTTP client starts
    └── flow.rs            — OAuthFlow state machine orchestrating the full flow
                             (flow_tests.rs: discovery and registration end to end)
```

## Key Design Decisions

### Provider-agnostic, no protocol opinions

This crate knows nothing about JMAP, IMAP, or any mail protocol. The `resource_url` parameter is just a protected resource endpoint — consumers decide what it points to.

### Scope is a parameter, not a constant

The OAuth scope is passed by the consumer as a `ScopeRequest` to `OAuthFlow::discover_and_register()`, `exchange_code()` and `refresh_access_token()`: the `required` scope (e.g. `"urn:ietf:params:oauth:scope:mail"`), which the tokens must grant, and `optional` ones for features (#176), welcome if granted. Optional scopes are asked for whether or not the metadata lists them (Fastmail grants Masked Email without listing it). A registration refused with them (`OAuthError::Registration`) is tried once more without them; a registration whose `scope` keeps only some keeps asking for only those (`OAuthFlow::optional_scope`). `TokenSet::scope` is what was granted (the answer's `scope`, else what was asked); consumers store it and pass it back as `optional` on renewal, so a refresh can't narrow the grant. The library never hardcodes a scope.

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

## Conformance to -08

draft-ietf-mailmaint-oauth-public-08 (2026-11-19) is a mailmaint working
group draft, not an RFC; it replaced -02, which this crate was first written
against. Every requirement it puts on a native client, and where it's met.
"Core" means `neverlight-mail-core` (`oauth_refresh.rs`, `session.rs`),
which stores and refreshes the tokens. Checked 2026-12-12 (#149).

| § | Requirement | Status |
|---|---|---|
| 2.1 | Metadata URL from the `WWW-Authenticate` of an unauthenticated request, else RFC 9728 §3.1 well-known | Done (`discovery.rs`). Stricter: a `resource_metadata` URL off the resource's origin isn't fetched (the well-known locations are tried instead) |
| 2.1 | Follow redirects on that request; the final URL is the resource | Not done, deliberately: no request in discovery follows a redirect. A session URL that redirects is not signed in to; the user gives the URL it redirects to |
| 2.1 | No redirects fetching the metadata | Done |
| 2.1 | `resource` identical to the URL, else not used; first `authorization_servers` entry | Done. A document without `resource` isn't used (it used to fall back to the URL) |
| 3.1 | Issuer is https, no userinfo, query, fragment, dot segments or encoded unreserved characters | Done (`profile::check_issuer`) |
| 3.1 | RFC 8414 location, then OpenID Connect's; only 200 + `application/json` counts; a redirect is an error | Done (`fetch_as_metadata`) |
| 3.2, 3.4 | Every required property present and conforming, `issuer` identical, endpoints https; else abort | Done (`profile::check_metadata`), all problems reported at once. Fastmail and Stalwart conform |
| 3.3.1, 5.2 | Resource indicator: the `protected_resources` entry that matches (parsed, longest path); none matching aborts | Done (`profile::resource_indicator`). Stalwart lists its origin, so that's the resource it gets, not the session URL |
| 5.2, 7.1 | Without `protected_resources`: the URL less query and fragment, and only to a host with the issuer's registrable domain | Narrower: only the issuer's own host name (never an IP address). The crate has no Public Suffix List; a narrower rule fails closed, as §9 asks |
| 4.1 | Registration body; `offline_access` registered when the server lists it | Done. `client_uri` comes from the consumer (all three apps: https). `logo_uri`, `tos_uri`, `policy_uri` aren't sent (optional) |
| 4.2 | Loopback URI registered as `http://127.0.0.1/…`, port added only in the request; private-use scheme with a dot | Done (`profile::registered_redirect_uri`; the Apple app uses `com.neverlight.mail://callback`). It used to register the port |
| 4.4 | The response's `redirect_uris` and `scope` win; abort if they lack what's needed; ignore a `client_secret` | Done. A registered scope without `offline_access`, or without an optional scope (#176), drops it from the request; without the required scope, the sign-in stops |
| 4.5 | Register again on every new sign-in; `invalid_client` means re-register | Done: COSMIC and TUI always ran the full flow; the Apple app's re-auth reused its client id and now registers again (`ffi_oauth_reauth_account` saves the whole grant). `invalid_client` is `NeedsCredentials`, which leads to that sign-in |
| 5.1 | Request parameters; S256; 43–128 char verifier; unguessable `state`; scope ⊆ registered | Done (`flow.rs`; verifier and state are 128 random unreserved characters) |
| 5.1 | With `offline_access`, `prompt=consent` (SHOULD) | Done |
| 5.1 | `login_hint` (optional) | Not sent |
| 5.3 | External user agent, never a web view | Done: the default browser (`open`) on COSMIC and TUI, `ASWebAuthenticationSession` (an in-app browser tab, RFC 8252 §6) on Apple |
| 5.4, 5.5 | Check `state` and `iss` before acting on a response or its error; ignore another `state` and keep waiting; abort on `iss` | Done (`callback.rs`, `redirect.rs`). On abort the app shows why; the loopback page only says the response arrived |
| 6.1 | Code exchange parameters; `resource` one of those sent | Done |
| 6.2 | `token_type` Bearer, case-insensitive; granted scope sufficient; refresh token in the code exchange | Done (`exchange.rs`). A DPoP token is refused |
| 6.3 | Be ready for a 401 at any time and get a new token | Core: a 401 means reconnect, and connecting refreshes. The SHOULD is done too: a request in the token's last tenth of life (at most 5 min before `expires_in`) renews it first, one renewal per client at a time; an idle account doesn't (`client/renewal.rs`) |
| 6.4 | Replace the stored refresh token when a new one comes; retry with the same one after a network error or 5xx; discard only on `invalid_grant`/`invalid_client` | Core: done |
| 6.4 | Persist the new refresh token before using the access token | Core: done; stored in the keyring, else memory (see §9). A token store that can't be read is `ConnectError::TokenStore`, `RetryLater`, and nothing is sent |
| 6.4 | One token request in flight per refresh token | Core: done within a process (a lock per account), reading the stored token under it. Across copies of one app, a lock file (#174). The TUI and the desktop app never share a grant (#377) |
| 6.5 | On `invalid_grant`/`invalid_client`, discard the tokens and sign in again | Core: done. The refresh token is deleted; the account asks for a new sign-in (`NeedsCredentials`, then `SignedOut` without asking the server again) |
| 7.1 | Decide per request URL, redirects included | The session URL passed discovery. Deviation: redirects are followed within the origin of a permitted URL (#16) without a fresh check against `protected_resources` |
| 7.2 | Service-supplied endpoints (`apiUrl`, `downloadUrl`, `uploadUrl`, `eventSourceUrl`) only if https and no template in scheme or authority | Core: done (`JmapSession::check_endpoints`, on connect and on every session refetch). A session fetched over plain http (the local test servers) may name http endpoints |
| 7.3 | Bearer in `Authorization` | Done (core) |
| 4.1, 6.1, 7.4 | DPoP | Not implemented: optional for the client. Every token is a bearer token; `dpop_bound_access_tokens` is never set |
| 7.3, 7.4 | SASL / OAUTHBEARER | Not applicable: JMAP only |
| 8 | Registered scopes | `urn:ietf:params:oauth:scope:mail` (core `OAUTH_SCOPE`), required; plus, optionally, Fastmail's Masked Email scope with `urn:ietf:params:jmap:core` (core `SIGN_IN_SCOPES`, #176) |
| 9 | TLS with certificate checks for every token | Done: rustls with webpki roots, `http_client_builder` |
| 9 | Refresh tokens never logged; in protected storage | Never logged. Kept in the OS keyring, else only in memory, never in a file, even where -08 would allow one (no keyring on the platform): a lost token costs a browser sign-in, which beats a long-lived token on disk. A plaintext copy left in the config file by an older version is moved out on first read, and the config file refuses to be written with one (core `secrets.rs`; app passwords and API tokens get the same rule). Headless hosts with no browser: #151 |
| 9 | Loopback listener on 127.0.0.1 only, one matching response, then closed | Done (`redirect.rs`) |

Where this crate is stricter than -08 or deviates from it, the row says
so. Anything new in a later draft goes in this table.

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

Tests are unit tests only — PKCE vectors, URL parsing, redirect callback parsing, HTML escaping, the -08 checks (`profile_tests.rs`), and HTTP against a recording server on 127.0.0.1 (`test_server.rs`): redirects (`http_tests.rs`), discovery and registration end to end (`flow_tests.rs`), token responses (`exchange.rs`). No network access required. The recording server is plain http, so in test builds only, `profile::secure` also accepts `http://127.0.0.1` where -08 requires https.

`just test-stalwart` signs in for real against Stalwart (core's `tests/oauth_signin.rs`), and its discovery test also runs against Fastmail's public metadata.

## What to Avoid

- Adding any GUI dependency
- Hardcoding scopes, app names, or provider-specific behavior
- Adding config file or keyring logic — that belongs in consumers
- Nested `if let` trees — see `docs/code-conventions.md` (repo root)
- Boolean flags to represent states — use enums with context
