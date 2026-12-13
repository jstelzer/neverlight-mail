//! JMAP Email methods (RFC 8621 §4).
//!
//! Email/query, Email/get, Email/set, Email/changes.

mod body;
mod flags;
mod junk;
mod original;
mod query;
mod thread_page;

pub use body::get_body;
pub use flags::{
    SearchFilter, destroy, move_batch, move_to, search, set_flag, set_flags_batch, trash,
};
pub use junk::JunkTraining;
pub use original::{InlinePart, Original, OriginalBody, OriginalLink, get_original};
pub use query::{get_summaries, query_and_get};
pub(crate) use thread_page::{fetch_thread_emails, fetch_thread_page, thread_email_ids};
