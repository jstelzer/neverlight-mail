//! BgResult apply dispatcher: maps background task results to state updates.
//! `dispatch` routes each result to the file for its domain.

mod actions;
mod connection;
mod conversation;
mod dispatch;
mod list;
