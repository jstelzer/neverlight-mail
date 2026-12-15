//! Search (#222): one query language for the cache's index and the
//! server's `Email/query`.

mod folder;
mod jmap;
mod order;
mod query;

pub use folder::SearchError;
pub(crate) use folder::mailbox_ids;
pub use jmap::SearchFilter;
pub use order::SearchOrder;
pub use query::SearchQuery;
pub(crate) use query::{Field, Keyword, Polarity, TermKind, Text, TextForm};
