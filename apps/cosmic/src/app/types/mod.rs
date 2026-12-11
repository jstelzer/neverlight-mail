//! The app's types, by domain: the model and its message enum, lifecycle
//! phases, account state, the thread list and conversation, and the optimistic
//! actions in flight. Re-exported whole; `app` re-exports them again.

mod account;
mod actions;
mod list;
mod message;
mod model;
mod phases;

pub use account::*;
pub use actions::*;
pub use list::*;
pub use message::*;
pub use model::*;
pub use phases::*;
