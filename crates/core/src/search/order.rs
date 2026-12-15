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

impl SearchOrder {
    /// The order after this one, for a results header that cycles: newest,
    /// oldest, best match, newest again.
    pub fn next(self) -> SearchOrder {
        match self {
            SearchOrder::Newest => SearchOrder::Oldest,
            SearchOrder::Oldest => SearchOrder::Relevance,
            SearchOrder::Relevance => SearchOrder::Newest,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_order_cycles() {
        let mut order = SearchOrder::default();
        let mut seen = Vec::new();
        for _ in 0..3 {
            seen.push(order);
            order = order.next();
        }
        assert_eq!(
            seen,
            vec![
                SearchOrder::Newest,
                SearchOrder::Oldest,
                SearchOrder::Relevance
            ]
        );
        assert_eq!(order, SearchOrder::Newest);
    }
}
