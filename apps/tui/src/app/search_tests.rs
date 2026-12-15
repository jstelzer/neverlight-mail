use super::*;

fn label(id: &str) -> String {
    format!("<{id}>")
}

#[test]
fn the_order_cycles() {
    let mut order = SearchOrder::default();
    let mut seen = Vec::new();
    for _ in 0..3 {
        seen.push(order);
        order = next_order(order);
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

#[test]
fn the_status_says_where_the_servers_are() {
    assert_eq!(
        summary(1, &ServerStatus::NotAsked, label),
        "1 result cached · Enter asks the server"
    );
    assert_eq!(
        summary(3, &ServerStatus::Asking, label),
        "3 results · asking the server…"
    );
    assert_eq!(
        summary(
            0,
            &ServerStatus::Answered {
                more: false,
                failed: vec![]
            },
            label
        ),
        "0 results"
    );
}

#[test]
fn a_failed_server_says_the_rows_are_cached_only() {
    let status = ServerStatus::Answered {
        more: true,
        failed: vec![
            ("a".into(), Response::Reconnect),
            ("b".into(), Response::PromptCredentials),
        ],
    };
    assert_eq!(
        summary(2, &status, label),
        "2 results · more at the end of the list · <a>: cached only, not connected \
         · <b>: cached only, sign in again"
    );
}
