//! Our own sorting rules (#339): the format (`format.rs`) and running them
//! on a message (`matching.rs`).

pub(crate) mod format;
pub(crate) mod matching;

pub use format::{
    Action, Condition, FORMAT, Loaded, Problem, Rule, RuleProblem, RuleSet, Scope, SenderCheck,
    Text, When, decode, encode, problems,
};
pub use matching::{Address, Incoming, Mark, Outcome, Sender, sort};
