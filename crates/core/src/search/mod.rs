//! Search (#222): one query language for the cache's index and the
//! server's `Email/query`.

mod folder;
mod jmap;
mod order;
mod query;
mod results;
mod suggest;

pub use folder::SearchError;
pub(crate) use folder::mailbox_ids;
pub use jmap::{AccountSearch, SearchFilter};
pub use order::SearchOrder;
pub(crate) use query::typed_words;
pub(crate) use query::{Field, Keyword, Polarity, TermKind, Text, TextForm};
pub use query::{SearchQuery, SearchScope};
pub use results::{Found, Results, SearchRow, ServerStatus};
pub use suggest::{Correction, Suggestion};
pub(crate) use suggest::{closest, max_distance, rewrite};
