//! "Did you mean" (#222 step 5): a word that finds nothing in the cache's
//! index, and the indexed word closest to it.
//!
//! The cache supplies the words (`fts5vocab` over its index, with how many
//! messages hold each); this decides which is closest. The distance is
//! Damerau-Levenshtein (optimal string alignment: an insertion, deletion,
//! substitution or swap of two neighbours costs 1), at most 1 for a word of
//! up to five characters and 2 for a longer one; nothing is suggested for
//! one or two. Among the closest, the word in the most messages wins.

use std::cmp::Reverse;

/// A search worth offering instead of one that found nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// The search as typed, each word not found replaced by its suggestion.
    pub query: String,
    /// Each word replaced, in the order typed.
    pub corrected: Vec<Correction>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correction {
    pub typed: String,
    /// As the index holds it: lower case, accents folded.
    pub suggested: String,
}

/// How far a suggestion for a word of `chars` characters may be from it.
pub(crate) fn max_distance(chars: usize) -> Option<usize> {
    match chars {
        0..=2 => None,
        3..=5 => Some(1),
        _ => Some(2),
    }
}

/// The candidate closest to `word`, within `max`, by distance and then by
/// the most messages; `word` itself never.
pub(crate) fn closest(
    word: &str,
    max: usize,
    candidates: impl IntoIterator<Item = (String, i64)>,
) -> Option<String> {
    let typed: Vec<char> = word.chars().collect();
    candidates
        .into_iter()
        .filter_map(|(term, docs)| {
            let chars: Vec<char> = term.chars().collect();
            if chars.len().abs_diff(typed.len()) > max {
                return None;
            }
            let d = distance(&typed, &chars);
            (d > 0 && d <= max).then_some((d, Reverse(docs), term))
        })
        .min()
        .map(|(_, _, term)| term)
}

/// The optimal string alignment distance between `a` and `b`.
pub(crate) fn distance(a: &[char], b: &[char]) -> usize {
    // Three rows of the table: two back (for a swap), the last, this one.
    let mut before: Vec<usize> = vec![0; b.len() + 1];
    let mut last: Vec<usize> = (0..=b.len()).collect();
    let mut row: Vec<usize> = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        row[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (last[j] + 1).min(row[j - 1] + 1).min(last[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(before[j - 2] + 1);
            }
            row[j] = best;
        }
        std::mem::swap(&mut before, &mut last);
        std::mem::swap(&mut last, &mut row);
    }
    last[b.len()]
}

/// `input` with each `(at, typed, suggested)` replaced: `at` is where
/// `typed` starts in it, in bytes.
pub(crate) fn rewrite(input: &str, corrections: &[(usize, &str, &str)]) -> String {
    let mut out = String::with_capacity(input.len());
    let mut from = 0;
    for &(at, typed, suggested) in corrections {
        out.push_str(&input[from..at]);
        out.push_str(suggested);
        from = at + typed.len();
    }
    out.push_str(&input[from..]);
    out
}

#[cfg(test)]
#[path = "suggest_tests.rs"]
mod tests;
