//! JMAP Email methods (RFC 8621 §4).
//!
//! Email/query, Email/get, Email/set, Email/changes.

mod body;
mod flags;
mod junk;
mod query;
mod thread_page;

pub use body::get_body;
pub use flags::{
    SearchFilter, check_set_errors, destroy, move_batch, move_to, search, set_flag,
    set_flags_batch, trash,
};
pub use junk::JunkTraining;
pub use query::{DEFAULT_PAGE_SIZE, QueryResult, get_summaries, query, query_and_get};
pub use thread_page::{fetch_thread_emails, fetch_thread_page, thread_email_ids};
