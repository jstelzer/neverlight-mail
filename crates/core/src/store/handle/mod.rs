//! `CacheHandle`: the async, `Clone + Send + Sync` facade over the cache thread.
//! `open` starts the thread; the other files add its methods by domain, each
//! forwarding one `CacheCmd` to the `*_queries` function behind it.

mod flags;
mod folders;
mod messages;
mod open;
mod threads;

pub use open::CacheHandle;
