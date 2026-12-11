//! Sync message handlers, extracted from sync.rs's handle_sync match arms
//! and split by what they act on. Each file adds methods to `AppModel`.

mod connection;
mod folders;
mod messages;
mod thread_list;
