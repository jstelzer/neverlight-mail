//! The server's request limits (RFC 8620 §2, the core capability), and how
//! the client keeps to them (#98): requests split to fit `maxObjectsInGet`
//! and `maxObjectsInSet`, checked against `maxCallsInRequest` and
//! `maxSizeRequest` before sending, and in-flight calls and uploads capped
//! at `maxConcurrentRequests` and `maxConcurrentUpload`.

use std::sync::Arc;

use tokio::sync::Semaphore;

use crate::engine::session::JmapSession;

/// What one request may hold and how many may run at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerLimits {
    pub max_objects_in_get: usize,
    pub max_objects_in_set: usize,
    pub max_calls_in_request: usize,
    pub max_size_request: Option<u64>,
    pub max_concurrent_requests: Option<usize>,
    pub max_concurrent_upload: Option<usize>,
}

impl ServerLimits {
    pub fn from_session(session: &JmapSession) -> Self {
        // A server advertising 0 would make every request impossible; take
        // it as 1.
        let at_least_one = |n: u32| (n as usize).max(1);
        ServerLimits {
            max_objects_in_get: at_least_one(session.max_objects_in_get),
            max_objects_in_set: at_least_one(session.max_objects_in_set),
            max_calls_in_request: at_least_one(session.max_calls_in_request),
            max_size_request: session.max_size_request,
            max_concurrent_requests: session.max_concurrent_requests.map(at_least_one),
            max_concurrent_upload: session.max_concurrent_upload.map(at_least_one),
        }
    }
}

/// Permits for in-flight API calls and uploads, shared by every clone of a
/// client. A server that doesn't say gets no cap.
#[derive(Debug, Clone)]
pub(crate) struct Gates {
    pub(crate) requests: Arc<Semaphore>,
    pub(crate) uploads: Arc<Semaphore>,
    sizes: (Option<usize>, Option<usize>),
}

impl Gates {
    pub(crate) fn new(limits: &ServerLimits) -> Self {
        let gate = |n: Option<usize>| Arc::new(Semaphore::new(n.unwrap_or(Semaphore::MAX_PERMITS)));
        Gates {
            requests: gate(limits.max_concurrent_requests),
            uploads: gate(limits.max_concurrent_upload),
            sizes: (limits.max_concurrent_requests, limits.max_concurrent_upload),
        }
    }

    /// Gates for a refreshed session: the same ones if its caps didn't
    /// change, so calls already in flight still count.
    pub(crate) fn carry(self, limits: &ServerLimits) -> Self {
        if self.sizes == (limits.max_concurrent_requests, limits.max_concurrent_upload) {
            self
        } else {
            Gates::new(limits)
        }
    }
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
