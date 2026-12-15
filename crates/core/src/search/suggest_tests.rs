use super::*;
use crate::engine::search::query::{TypedWord, typed_words};

fn d(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    distance(&a, &b)
}

fn words(pairs: &[(&str, i64)]) -> Vec<(String, i64)> {
    pairs.iter().map(|(w, n)| (w.to_string(), *n)).collect()
}

#[test]
fn each_edit_costs_one() {
    assert_eq!(d("budget", "budget"), 0);
    assert_eq!(d("budjet", "budget"), 1, "substitution");
    assert_eq!(d("budgt", "budget"), 1, "insertion");
    assert_eq!(d("buddget", "budget"), 1, "deletion");
    assert_eq!(d("bugdet", "budget"), 1, "two neighbours swapped");
    assert_eq!(d("", "abc"), 3);
    assert_eq!(d("abc", ""), 3);
    assert_eq!(d("ca", "abc"), 3, "OSA: no edit after a swap");
}

#[test]
fn characters_not_bytes() {
    assert_eq!(d("resumé", "resume"), 1);
    assert_eq!(d("日本語", "日本"), 1);
}

#[test]
fn short_words_get_less_room() {
    assert_eq!(max_distance(2), None);
    assert_eq!(max_distance(3), Some(1));
    assert_eq!(max_distance(5), Some(1));
    assert_eq!(max_distance(6), Some(2));
}

#[test]
fn the_closest_then_the_most_used_wins() {
    let candidates = words(&[("budgets", 3), ("budget", 50), ("fudge", 900), ("budge", 2)]);
    // budget, budgets and budge are all 1 from "budgt"; budget is in most.
    assert_eq!(
        closest("budgt", 1, candidates.clone()),
        Some("budget".into())
    );
    // At 2, "bdget" is 1 from budget and 2 from budge.
    assert_eq!(closest("bdget", 2, candidates), Some("budget".into()));
}

#[test]
fn nothing_close_enough_is_nothing() {
    assert_eq!(closest("invoice", 2, words(&[("budget", 9)])), None);
    assert_eq!(closest("budget", 2, words(&[("budget", 9)])), None);
}

#[test]
fn rewrite_replaces_only_the_words() {
    let input = "from:alcie budjet \"q3 plan\"";
    assert_eq!(
        rewrite(input, &[(5, "alcie", "alice"), (11, "budjet", "budget")]),
        "from:alice budget \"q3 plan\""
    );
}

#[test]
fn the_words_a_suggestion_can_correct() {
    let typed = |input| {
        typed_words(input)
            .into_iter()
            .map(|TypedWord { at, value }| (at, value))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        typed("budjet from:alcie -spam \"q3 plan\" in:inbox is:foo subject:repot"),
        vec![(0, "budjet"), (12, "alcie"), (58, "repot")]
    );
    assert_eq!(typed("  -x  résumé"), vec![(6, "résumé")]);
}
