//! Account configuration: the config file (`file`), accounts resolved from it
//! or the environment (`resolve`) into runtime ones (`account`), and the
//! persisted pane layout (`layout`).

mod account;
mod file;
mod layout;
mod resolve;

pub use account::{
    new_account_id, AccountConfig, AccountId, AuthMethod, DEFAULT_JMAP_SESSION_URL, ENV_ACCOUNT_ID,
};
pub use file::{
    remove_account, AccountCapabilities, AuthBackend, FileAccountConfig, HistorySync,
    MultiAccountFileConfig, PasswordBackend,
};
pub use layout::LayoutConfig;
pub use resolve::{
    resolve_all_accounts, resolve_all_accounts_detailed, resolve_token, AccountResolution,
    AccountResolutionError, ConfigNeedsInput,
};
