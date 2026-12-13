//! The OAuth scopes a browser sign-in asks for (#176): mail, required,
//! and each shipped feature's, optional.

/// The OAuth scope for mail access (draft-ietf-mailmaint-oauth-public), used
/// when signing in and when refreshing. `urn:ietf:params:jmap:*` strings are
/// JMAP capability names, not scopes: Fastmail tolerates them, Stalwart
/// lists only this one.
pub const OAUTH_SCOPE: &str = "urn:ietf:params:oauth:scope:mail";

/// Asked for at sign-in beside `OAUTH_SCOPE`, for features (#176): Fastmail's
/// Masked Email (#177), which it grants only with `jmap:core` too, and
/// contacts (#179), by its OAuth scope, as Fastmail and Stalwart list it. A server
/// that won't register them is signed in for mail alone; a feature checks the
/// session's capabilities, never the scope.
const OAUTH_OPTIONAL_SCOPES: &str = "urn:ietf:params:jmap:core https://www.fastmail.com/dev/maskedemail \
     urn:ietf:params:oauth:scope:contacts";

/// What every frontend's browser sign-in asks for: mail, and the features'
/// scopes (#176).
pub const SIGN_IN_SCOPES: neverlight_mail_oauth::ScopeRequest<'static> =
    neverlight_mail_oauth::ScopeRequest {
        required: OAUTH_SCOPE,
        optional: OAUTH_OPTIONAL_SCOPES,
    };
