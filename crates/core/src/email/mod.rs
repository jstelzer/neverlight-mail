//! JMAP Email methods (RFC 8621 §4).
//!
//! Email/query, Email/get, Email/set, Email/changes.

mod body;
mod flags;
mod junk;
mod membership;
mod original;
mod query;
mod search;
mod search_account;
mod thread_page;

pub use body::get_body;
pub(crate) use flags::patch_batch;
pub use flags::{destroy, move_batch, move_to, set_flag, set_flags_batch, trash};
pub use junk::JunkTraining;
pub(crate) use membership::{ids_in_mailbox, mailboxes_of};
pub(crate) use original::authentication_results;
pub use original::{InlinePart, Original, OriginalBody, OriginalLink, get_original};
pub use query::{get_summaries, query_and_get};
pub use search::{SearchCursor, SearchFrom, SearchHit, SearchPage, Snippet, SnippetPart, search};
pub use search_account::search_account;
pub(crate) use thread_page::{fetch_thread_emails, fetch_thread_page, thread_email_ids};
