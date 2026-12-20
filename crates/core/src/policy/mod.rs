//! Decisions every frontend makes the same way (#17).
//!
//! The three frontends run on three runtimes (tokio + mpsc in the TUI, iced
//! tasks in COSMIC, Swift actors), and each keeps its own mechanism: tasks,
//! cancellation, stale-result epochs. What they share is here: the rules
//! those mechanisms follow. Everything in this module is synchronous, does no
//! I/O and reads no clock, so the Rust frontends call it directly and Swift
//! through small synchronous FFI functions, as with `rights` (#103). Anything
//! that needs `async` is mechanism and belongs in the frontend.

mod backoff;
mod failure;
mod mark_read;
mod new_mail;
mod push;
mod reads;
mod refresh;
mod sync_retry;

pub use backoff::reconnect_delay;
pub use failure::{Doing, Response, respond};
pub use mark_read::MarkRead;
pub use new_mail::{NewMail, NewMailWatch, Notify};
pub use push::{POLL_INTERVAL, PUSH_REPROBE_AFTER, PushEnded};
pub(crate) use push::{PushResponse, RELISTEN_AFTER_CLOSE, push_ended};
pub use reads::{ReadGuard, ReadTicket};
pub use refresh::{
    Finish, REFRESH_STUCK_AFTER, RefreshDecision, RefreshGate, RefreshTicket, Urgency,
};
pub use sync_retry::{Retry, RetryTicket, SyncRetry};
