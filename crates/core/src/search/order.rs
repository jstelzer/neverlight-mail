/// The order search results come in (#222), chosen in each client's results
/// header. Only the cache can rank by relevance: JMAP's `Email/query` sorts
/// by properties (RFC 8621 §4.4.2), never by how well a message matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchOrder {
    /// Newest first.
    #[default]
    Newest,
    /// Oldest first.
    Oldest,
    /// Best match first (the cache's bm25: the subject weighted most), the
    /// newer first among equals. A search with no text to match (only
    /// `is:`, `in:`, dates) has nothing to rank and comes newest first.
    Relevance,
}
