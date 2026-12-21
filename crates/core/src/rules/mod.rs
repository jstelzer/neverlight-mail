//! Our own sorting rules (#339): the format (`format.rs`), running them on a
//! message (`matching.rs`), where they're kept (`store.rs`), and running
//! them on new mail (`run.rs`).

pub(crate) mod format;
pub(crate) mod matching;
pub(crate) mod run;
pub(crate) mod store;

pub use format::{
    Action, Condition, FORMAT, Loaded, Problem, Rule, RuleProblem, RuleSet, Scope, SenderCheck,
    Text, When, decode, encode, new_rule_id, problem_lines, problems,
};
pub use matching::{Address, Incoming, Mark, Outcome, Sender, sort};
pub use run::{Home, NotSorted, Run, Settled, Sorted, find_home, holds_rules, settle, sort_new};
pub use store::{Found, SaveError, Version, is_rules_folder, load, save};
