//! Where the client follows a redirect (#16): within the origin it asked,
//! never out of it.
//!
//! reqwest drops `Authorization` when a redirect leaves the origin, but it
//! still follows: a 307 sends the request's body (a draft, a submission)
//! to the other site, and the client takes that site's answer as the
//! server's. At connect, that answer is the session, whose `apiUrl` the
//! token then goes to. So the token and the mail go only to the origins the
//! server's session names: a redirect that leaves the origin isn't
//! followed, and the 3xx comes back as an error (`JmapError::Redirected`,
//! `ConnectError::Redirected`).

use reqwest::redirect::{Attempt, Policy};

/// At most this many redirects within the origin, like reqwest's default.
const MAX_REDIRECTS: usize = 10;

/// Follow redirects within the first request's origin only.
pub(crate) fn same_origin() -> Policy {
    Policy::custom(follow)
}

fn follow(attempt: Attempt<'_>) -> reqwest::redirect::Action {
    let Some(first) = attempt.previous().first() else {
        return attempt.stop();
    };
    if first.origin() != attempt.url().origin() {
        return attempt.stop();
    }
    if attempt.previous().len() > MAX_REDIRECTS {
        return attempt.error("too many redirects");
    }
    attempt.follow()
}

/// The origin a redirect points to, for an error message: scheme, host and
/// port, never the path or query (they can carry tokens).
pub(crate) fn target_origin(resp: &reqwest::Response) -> String {
    resp.headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|l| resp.url().join(l).ok())
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_else(|| "an unknown site".into())
}
