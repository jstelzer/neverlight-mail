mod connect;
mod contacts;
mod drafts;
mod error;
mod fixtures;
mod folders;
mod mailto;
mod masked_email;
mod oauth;
mod original;
mod outbox;
mod policy;
mod push;
mod push_subscription;
mod removed;
mod rules;
mod search;
mod session;
mod settings;
mod setup;
mod trust;
mod types;
mod vacation;

pub use connect::*;
pub use contacts::*;
pub use drafts::FfiResumedDraft;
pub use fixtures::*;
pub use folders::*;
pub use mailto::ffi_parse_mailto;
pub use masked_email::*;
pub use oauth::*;
pub use original::FfiOriginal;
pub use outbox::FfiOutboxList;
pub use policy::*;
pub use push::{FfiPushWaiter, ffi_fixture_push_change, ffi_push_waiter};
pub use push_subscription::{
    FfiSubscriptionList, ffi_fixture_echo_push_access, ffi_fixture_echo_push_target,
    ffi_fixture_echo_unsubscribed, ffi_fixture_subscribed, ffi_fixture_subscription_list,
};
pub use rules::{
    FfiRuleSetBuilder, FfiRules, ffi_fixture_rules, ffi_is_rules_folder, ffi_rule_set_builder,
};
pub use search::{FfiSearch, FfiSearchRows};
pub use settings::*;
pub use setup::*;
pub use trust::*;
pub use types::*;
pub use vacation::*;

// swift-bridge 0.1.59's generated glue casts opaque-type pointers to their own
// type when they're returned inside Result, which trips clippy's
// unnecessary_cast. The bridge macro drops attributes on `mod ffi`, so the
// expectation goes on the file that holds only the bridge declaration.
// `expect` rather than `allow`: once swift-bridge stops generating the casts,
// this warns and the exception can go.
#[expect(
    clippy::unnecessary_cast,
    reason = "swift-bridge generated code: same-type casts of opaque pointers"
)]
mod declarations;

use declarations::ffi;
use declarations::{FfiDrained, FfiUnqueued};

#[cfg(test)]
#[path = "sendable_tests.rs"]
mod sendable_tests;
