//! Whether a request that failed in transport may be sent again (#16).

use super::MethodCall;

/// Whether a `reqwest::Error` represents a transient transport failure worth retrying.
fn is_transient_transport(e: &reqwest::Error) -> bool {
    e.is_connect() || e.is_timeout() || e.is_request()
}

/// When a request that failed in transport may be sent again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Resend {
    /// Only reads: sending it twice changes nothing.
    Always,
    /// It changes something: only if it never reached the server (no
    /// connection). Once sent, a lost reply leaves the outcome unknown, and
    /// sending it again could do it twice (a second submission is a second
    /// delivery). The caller finds out what happened (the outbox:
    /// `already_sent`).
    IfNeverSent,
}

impl Resend {
    pub(super) fn of(calls: &[MethodCall]) -> Resend {
        const READS: [&str; 4] = ["/get", "/query", "/changes", "/queryChanges"];
        let reads = calls
            .iter()
            .all(|c| c.0 == "Core/echo" || READS.iter().any(|r| c.0.ends_with(r)));
        if reads {
            Resend::Always
        } else {
            Resend::IfNeverSent
        }
    }

    pub(super) fn allows(self, e: &reqwest::Error) -> bool {
        is_transient_transport(e) && (self == Resend::Always || e.is_connect())
    }
}
