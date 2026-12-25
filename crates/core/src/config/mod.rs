//! Account configuration: the config file (`file`), accounts resolved from it
//! or the environment (`resolve`) into runtime ones (`account`), the
//! persisted pane layout (`layout`) and view choices (`view`). Which app's
//! files they are is `home`; `adopt` is the TUI's move to its own (#377).

mod account;
mod adopt;
mod client;
pub(crate) mod environment;
mod file;
mod home;
mod layout;
mod removal;
mod resolve;
mod view;

pub use account::{AccountConfig, AccountId, AuthMethod, DEFAULT_JMAP_SESSION_URL, new_account_id};
pub use adopt::{Adopted, adopt_desktop_accounts};
pub use client::{Client, ClientPrefs, TerminalNotice};
pub use file::{
    AccountCapabilities, AuthBackend, FileAccountConfig, HistorySync, MultiAccountFileConfig,
};
pub(crate) use file::{PasswordBackend, atomic_write, config_dir, open_lock_file};
pub use home::use_tui_home;
pub(crate) use home::{current as current_home, databases_dir};
pub use layout::LayoutConfig;
pub use removal::{clean_removed, finish_removals, remove_account};
pub use resolve::{ConfigNeedsInput, Resolved, resolve_accounts, resolve_all_accounts};
pub use view::{OriginalPlace, ViewConfig};
