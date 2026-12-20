//! Account configuration: the config file (`file`), accounts resolved from it
//! or the environment (`resolve`) into runtime ones (`account`), the
//! persisted pane layout (`layout`) and view choices (`view`).

mod account;
mod client;
mod file;
mod layout;
mod resolve;
mod view;

pub use account::{AccountConfig, AccountId, AuthMethod, DEFAULT_JMAP_SESSION_URL, new_account_id};
pub use client::{Client, ClientPrefs, TerminalNotice};
pub use file::{
    AccountCapabilities, AuthBackend, FileAccountConfig, HistorySync, MultiAccountFileConfig,
    remove_account,
};
pub(crate) use file::{PasswordBackend, atomic_write, config_dir, open_lock_file};
pub use layout::LayoutConfig;
pub use resolve::{ConfigNeedsInput, resolve_all_accounts};
pub use view::{OriginalPlace, ViewConfig};
