//! The public API is the modules below `engine`: each re-exports what the apps,
//! the FFI and the integration tests use (#17). Everything else is private to
//! the crate, and the `unreachable_pub` lint (Cargo.toml) keeps it so: an item
//! marked `pub` that isn't re-exported here fails the build. To widen the API,
//! add the item to its module's list.

// The implementation. `#[path = "."]` keeps its files where they are
// (src/store/, src/push.rs, ...); inside the crate they're `crate::engine::*`.
#[path = "."]
mod engine {
    pub(crate) mod account_identity;
    pub(crate) mod address;
    pub(crate) mod attachment;
    pub(crate) mod backfill;
    pub(crate) mod blob;
    pub(crate) mod capabilities;
    pub(crate) mod clear_text;
    pub(crate) mod client;
    pub(crate) mod config;
    pub(crate) mod contacts;
    pub(crate) mod datefmt;
    pub(crate) mod drafts;
    pub(crate) mod email;
    pub(crate) mod error;
    pub(crate) mod folders;
    pub(crate) mod keyring;
    pub(crate) mod limits;
    pub(crate) mod mailbox;
    pub(crate) mod mailto;
    pub(crate) mod masked_email;
    pub(crate) mod mime;
    pub(crate) mod models;
    pub(crate) mod oauth_refresh;
    pub(crate) mod oauth_scopes;
    pub(crate) mod parse;
    pub(crate) mod policy;
    pub(crate) mod push;
    pub(crate) mod push_subscription;
    pub(crate) mod reply;
    pub(crate) mod rights;
    pub(crate) mod rules;
    pub(crate) mod search;
    pub(crate) mod secrets;
    pub(crate) mod session;
    pub(crate) mod setup;
    pub(crate) mod store;
    pub(crate) mod submit;
    pub(crate) mod sync;
    pub(crate) mod threads;
    pub(crate) mod trust;
    pub(crate) mod types;
    pub(crate) mod vacation;
    pub(crate) mod vault;
}

#[cfg(test)]
mod fake_jmap;
#[cfg(test)]
mod test_http;
#[cfg(test)]
mod test_secrets;

pub mod account_identity {
    pub use crate::engine::account_identity::{
        NewAccount, ServerIdentity, Unconfirmed, confirm_mailbox, ensure_new,
    };
}

pub mod attachment {
    pub use crate::engine::attachment::{
        OpenError, downloads_dir, may_open, open, read_file, safe_filename, save,
    };
}

pub mod backfill {
    pub use crate::engine::backfill::{BackfillStep, backfill_batch, backfill_order, sync_history};
}

pub mod client {
    pub use crate::engine::client::renewal::Access;
    pub use crate::engine::client::{JmapClient, JmapResponse};
}

pub mod config {
    pub use crate::engine::config::{
        AccountCapabilities, AccountConfig, AccountId, Adopted, AuthBackend, AuthMethod, Client,
        ClientPrefs, ConfigNeedsInput, DEFAULT_JMAP_SESSION_URL, FileAccountConfig, HistorySync,
        LayoutConfig, MultiAccountFileConfig, OriginalPlace, Resolved, TerminalNotice, ViewConfig,
        adopt_desktop_accounts, clean_removed, finish_removals, new_account_id, remove_account,
        resolve_accounts, resolve_all_accounts, use_tui_home,
    };
}

pub mod datefmt {
    pub use crate::engine::datefmt::{full_date, list_date};
}

pub mod drafts {
    pub use crate::engine::drafts::{
        AttachmentLimits, AttachmentRefusal, Discarded, Draft, DraftId, DraftSync,
        MAX_ATTACHMENT_BYTES, OutboxItem, PushNotice, PushOutcome, RespondsTo, SavedDraft,
        SendError, SendMailboxes, SendRefusal, SendState, destroy_server_copy, discard, import,
        push, push_pending, resume, send,
    };
    pub mod outbox {
        pub use crate::engine::drafts::outbox::{Drained, drain, list, queue, retry, unqueue};
    }
}

pub mod email {
    pub use crate::engine::email::{
        InlinePart, JunkTraining, Original, OriginalBody, OriginalLink, SearchCursor, SearchFrom,
        SearchHit, SearchPage, Snippet, SnippetPart, destroy, get_body, get_original,
        get_summaries, move_batch, move_to, query_and_get, search, search_account, set_flag,
        set_flags_batch, trash,
    };
}

pub mod error {
    pub use crate::engine::error::{ConnectError, Failure, JmapError, Recovery, SetErrorKind};
}

pub mod folders {
    pub use crate::engine::folders::{
        FolderRefusal, check_delete, check_rename, check_top_level, create, delete, delete_warning,
        rename,
    };
}

pub mod keyring {
    pub use crate::engine::secrets::store_app_password;
}

pub mod secrets {
    pub use crate::engine::secrets::{Storage, create_vault, open_vault, storage};
    pub use crate::engine::vault::{MIN_PASSPHRASE, VaultError, check_passphrase};
}

pub mod mailbox {
    pub use crate::engine::mailbox::{
        create, destroy, fetch_all, find_by_role, folder_depths, parse_mailboxes_from_list, rename,
    };
}

pub mod mailto {
    pub use crate::engine::mailto::{MailtoError, MailtoRequest, is_mailto, parse};
}

pub mod mime {
    pub use crate::engine::mime::{LinkRefused, open_link};
}

pub mod models {
    pub use crate::engine::models::{
        AttachmentData, Coverage, CoverageEnd, Folder, MessageSummary, PageEnd, ThreadCursor,
        ThreadEmail, ThreadSummary,
    };
}

pub mod policy {
    pub use crate::engine::policy::{
        Doing, Finish, MarkRead, NewMail, NewMailWatch, Notify, POLL_INTERVAL, PUSH_REPROBE_AFTER,
        REFRESH_STUCK_AFTER, ReadGuard, ReadTicket, RefreshDecision, RefreshGate, RefreshTicket,
        Response, Retry, RetryTicket, SyncRetry, Urgency, reconnect_delay, respond,
    };
}

pub mod trust {
    pub use crate::engine::trust::{
        Decision, Dmarc, TrustLevel, TrustedSender, Untrusted, decide, decode, encode, level_for,
        sender_of, trust, untrust,
    };
}

pub mod push {
    pub use crate::engine::push::{
        ChangeCause, EventSourceConfig, PushStop, StateChange, build_event_source_url, listen,
        watch,
    };
}

pub mod reply {
    pub use crate::engine::reply::{Original, Own, ReplyScope, recipients};
}

pub mod rights {
    pub use crate::engine::rights::{MailboxRights, Right, check_flag, check_move};
}

pub mod rules {
    pub use crate::engine::rules::{
        Action, Address, Condition, Edit, FORMAT, Field, Incoming, Kind, Loaded, Mark, Outcome,
        Problem, Rule, RuleProblem, RuleSet, Scope, Sender, SenderCheck, Shift, Test, Text,
        WHEN_LABELS, When, decode, edit, encode, new_rule, new_rule_id, problem_lines, problems,
        sort, text_of,
    };
    pub use crate::engine::rules::{
        Found, Home, Looks, NotSorted, Rules, Run, SETTLE_WAIT, SaveError, Settled, Sorted,
        Version, Watcher, find_home, holds_rules, is_rules_folder, load, save, settle, skip_new,
        sort_created, sort_new,
    };
}

pub mod session {
    pub use crate::engine::oauth_scopes::{OAUTH_SCOPE, SIGN_IN_SCOPES};
    pub use crate::engine::session::JmapSession;
}

pub mod setup {
    pub use crate::engine::setup::{
        AccountChoices, Credential, FieldId, GrantReceiver, OAuthGrant, Received, SetupFields,
        SetupInput, SetupModel, SetupOutcome, SetupRequest, SetupStep, SetupTransition, SignIn,
        SignsIn, TransferError, Verified, VerifiedReauth, VerifyError, key_fingerprint,
        needs_input_after_connect_error, parse_email_list, save_new_account, save_reauth,
        seal_grant, verify, verify_reauth,
    };
}

pub mod search {
    pub use crate::engine::search::{
        AccountSearch, Correction, Found, Results, SearchError, SearchFilter, SearchOrder,
        SearchQuery, SearchRow, SearchScope, ServerStatus, Suggestion,
    };
}

pub mod store {
    pub use crate::engine::store::{CacheError, CacheHandle, Unqueued};
}

pub mod submit {
    pub use crate::engine::submit::{
        Identity, get_identities, ordered_senders, reply_sender, resolve_sender, sender_choices,
    };
}

pub mod sync {
    pub use crate::engine::sync::{EmailChanges, sync_email_changes, sync_mailboxes};
}

pub mod threads {
    pub use crate::engine::threads::{
        THREAD_PAGE_SIZE, cached_conversation, load_conversation, move_thread, set_thread_flag,
        thread_flag_changes, threads_page,
    };
}

pub mod types {
    pub use crate::engine::types::FlagOp;
}

pub mod contacts {
    pub use crate::engine::contacts::{
        Contact, ContactsSync, complete, matches, offered, sync, typing,
    };
}

pub mod masked_email {
    pub use crate::engine::masked_email::{
        BadSite, MaskedEmail, MaskedEmailAccess, MaskedEmailError, MaskedState, NewMaskedEmail,
        Purpose, access, create, edit, list, recipients, sent_to, set_state,
    };
}

pub mod push_subscription {
    pub use crate::engine::push_subscription::{
        Listed, PushTarget, Subscribed, destroy, listed, subscribe, unsubscribe, verify,
    };
}

pub mod vacation {
    pub use crate::engine::vacation::{
        AutoReply, BadDay, VacationError, VacationForm, VacationResponse, get, set,
    };
}

// Core types, also at the crate root
pub use engine::types::{
    BlobId, EmailId, FlagOp, Flags, IdentityId, MailboxId, MailboxRole, State, SyncEvent, ThreadId,
};
