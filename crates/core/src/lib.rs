pub mod account_identity;
pub mod address;
pub mod attachment;
pub mod backfill;
pub mod client;
pub mod config;
pub mod datefmt;
pub mod discovery;
pub mod drafts;
pub mod email;
pub mod error;
pub mod keyring;
pub mod limits;
pub mod mailbox;
pub mod mime;
pub mod models;
pub mod parse;
pub mod policy;
pub mod push;
pub mod reply;
pub mod rights;
pub mod session;
pub mod setup;
pub mod store;
pub mod submit;
pub mod sync;
#[cfg(test)]
mod test_http;
pub mod threads;
pub mod types;

// Re-export core types for consumers
pub use types::{
    BlobId, EmailId, FlagOp, Flags, IdentityId, MailboxId, MailboxRole, State, SyncEvent, ThreadId,
};
