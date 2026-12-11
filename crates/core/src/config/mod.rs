//! Account configuration: the config file (`file`), accounts resolved from it
//! or the environment (`resolve`) into runtime ones (`account`), and the
//! persisted pane layout (`layout`).

mod account;
mod file;
mod layout;
mod resolve;

pub use account::{
    AccountConfig, AccountId, AuthMethod, DEFAULT_JMAP_SESSION_URL, ENV_ACCOUNT_ID, new_account_id,
};
pub use file::{
    AccountCapabilities, AuthBackend, FileAccountConfig, HistorySync, MultiAccountFileConfig,
    PasswordBackend, remove_account,
};
pub use layout::LayoutConfig;
pub use resolve::{
    AccountResolution, AccountResolutionError, ConfigNeedsInput, resolve_all_accounts,
    resolve_all_accounts_detailed, resolve_token,
};
