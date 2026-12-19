use super::*;

#[test]
fn the_default_is_todays_five_seconds() {
    assert_eq!(MarkRead::default(), MarkRead::After5s);
    assert_eq!(MarkRead::default().delay(), Some(Duration::from_secs(5)));
}

#[test]
fn never_has_no_delay_and_immediately_has_none_to_wait() {
    assert_eq!(MarkRead::Never.delay(), None);
    assert_eq!(MarkRead::Immediately.delay(), Some(Duration::ZERO));
}

#[test]
fn the_choices_are_ordered_by_delay_with_never_last() {
    let delays: Vec<Option<u64>> = MarkRead::ALL
        .iter()
        .map(|c| c.delay().map(|d| d.as_secs()))
        .collect();
    assert_eq!(delays, [Some(0), Some(2), Some(5), Some(10), None]);
}

#[test]
fn every_key_reads_back_and_matches_serde() {
    for choice in MarkRead::ALL {
        assert_eq!(MarkRead::from_key(choice.key()), choice);
        assert_eq!(
            serde_json::to_value(choice).unwrap(),
            serde_json::json!(choice.key())
        );
    }
}

#[test]
fn an_unknown_key_is_the_default() {
    assert_eq!(MarkRead::from_key(""), MarkRead::After5s);
    assert_eq!(MarkRead::from_key("30s"), MarkRead::After5s);
}

#[test]
fn next_steps_through_every_choice_and_wraps() {
    let mut seen = vec![MarkRead::Immediately];
    let mut c = MarkRead::Immediately.next();
    while c != MarkRead::Immediately {
        seen.push(c);
        c = c.next();
    }
    assert_eq!(seen, MarkRead::ALL);
}
