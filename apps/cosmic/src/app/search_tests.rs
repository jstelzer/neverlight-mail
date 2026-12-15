use super::*;

fn label(id: &str) -> String {
    format!("<{id}>")
}

#[test]
fn the_header_offers_every_order_once() {
    let mut order = SearchOrder::default();
    for (listed, _) in ORDERS {
        assert_eq!(listed, order, "listed in core's cycle");
        order = order.next();
    }
}

#[test]
fn every_operator_is_described() {
    assert!(
        OPERATORS
            .iter()
            .all(|(op, what)| !op.is_empty() && !what.is_empty())
    );
}

#[test]
fn the_status_says_where_the_servers_are() {
    assert_eq!(
        summary(1, &ServerStatus::NotAsked, label),
        "1 result in the cache · Enter asks the server"
    );
    assert_eq!(
        summary(3, &ServerStatus::Asking, label),
        "3 results · asking the server…"
    );
}

#[test]
fn a_failed_server_says_the_rows_are_cached_only() {
    let status = ServerStatus::Answered {
        more: false,
        failed: vec![("a".into(), Response::PromptCredentials)],
    };
    assert_eq!(
        summary(2, &status, label),
        "2 results · <a>: cached results only, sign in again"
    );
}
