//! Our own sorting rules (#339): the format (`format.rs`), running them on a
//! message (`matching.rs`), and where they're kept (`store.rs`).

pub(crate) mod format;
pub(crate) mod matching;
pub(crate) mod store;

pub use format::{
    Action, Condition, FORMAT, Loaded, Problem, Rule, RuleProblem, RuleSet, Scope, SenderCheck,
    Text, When, decode, encode, problems,
};
pub use matching::{Address, Incoming, Mark, Outcome, Sender, sort};
pub use store::{Found, SaveError, Version, load, save};
