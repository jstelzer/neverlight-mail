//! The sorting rules' bridge (#339): core's `rules`. Swift finds the home
//! account (`holds_rules` on each session), loads the rules there, reads
//! them rule by rule as flat structs, and saves an edit through a builder;
//! core keeps the format and checks it. Each session runs the rules it's
//! given after its own sync. Bridge code lives in `bridge/rules.rs`.

use super::super::*;
use super::ffi::FfiError;

#[swift_bridge::bridge]
mod ffi_rules {
    enum FfiRulesState {
        // No rules yet.
        Nothing,
        Rules,
        // Not run; replaced only if the user says so.
        Unreadable { why: String },
        // From a newer client: neither run nor replaced.
        Newer { format: u32 },
    }

    enum FfiRuleScope {
        AllAccounts,
        // One account, as its server names it (the session's server_username,
        // server_account_id).
        Account {
            username: String,
            account_id: String,
        },
    }

    // How a rule's conditions combine (`Any` is Swift's).
    enum FfiRuleWhen {
        AllHold,
        AnyHolds,
    }

    // A rule without its conditions and actions. A blank id: a new rule.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiRuleHead {
        id: String,
        name: String,
        scope: FfiRuleScope,
        when: FfiRuleWhen,
    }

    enum FfiConditionField {
        From,
        // To or Cc.
        To,
        Subject,
        ListId,
        SenderInContacts,
    }

    enum FfiTextTest {
        Is,
        Contains,
    }

    enum FfiSenderCheck {
        None,
        DmarcPass,
    }

    // One condition; `test`, `value` and `check` count only where its field
    // has them (`check`: From).
    #[swift_bridge(swift_repr = "struct")]
    struct FfiCondition {
        field: FfiConditionField,
        test: FfiTextTest,
        value: String,
        check: FfiSenderCheck,
    }

    enum FfiActionKind {
        Move,
        MarkRead,
        Star,
        Stop,
    }

    // One action; `mailbox` (a mailbox ID) counts for Move only.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiRuleAction {
        kind: FfiActionKind,
        mailbox: String,
    }

    #[swift_bridge(already_declared)]
    enum FfiError {}

    extern "Rust" {
        #[swift_bridge(already_declared)]
        type FfiJmapSession;

        // Whether this account holds the rules message.
        async fn holds_rules(self: &FfiJmapSession) -> Result<bool, FfiError>;
        // The rules this account holds, as the home account.
        async fn load_rules(self: &FfiJmapSession) -> Result<FfiRules, FfiError>;
        // Save `edited` over `base` (what was loaded); the saved rules. Fails
        // if another app saved first, or the edit has a problem.
        async fn save_rules(
            self: &FfiJmapSession,
            base: &FfiRules,
            edited: &FfiRuleSetBuilder,
        ) -> Result<FfiRules, FfiError>;
        // Run these after each sync of this account (none unless they're
        // readable rules).
        fn use_rules(self: &FfiJmapSession, rules: &FfiRules);
        // Run none.
        fn clear_rules(self: &FfiJmapSession);
        // What sorting new mail failed to do since the last call, each line
        // for the status.
        fn take_sort_report(self: &FfiJmapSession) -> Vec<String>;
        // This account as rules name it.
        fn server_username(self: &FfiJmapSession) -> String;
        fn server_account_id(self: &FfiJmapSession) -> String;
    }

    extern "Rust" {
        // Rules as loaded or saved.
        type FfiRules;

        fn rules_state(&self) -> FfiRulesState;
        fn rule_count(&self) -> u32;
        fn rule_head(&self, rule: u32) -> FfiRuleHead;
        fn condition_count(&self, rule: u32) -> u32;
        fn condition(&self, rule: u32, index: u32) -> FfiCondition;
        fn action_count(&self, rule: u32) -> u32;
        fn action(&self, rule: u32, index: u32) -> FfiRuleAction;
    }

    extern "Rust" {
        // An edited set, built rule by rule: each condition and action goes to
        // the rule added last.
        type FfiRuleSetBuilder;

        fn ffi_rule_set_builder() -> FfiRuleSetBuilder;
        fn add_rule(&mut self, head: FfiRuleHead);
        fn add_condition(&mut self, condition: FfiCondition);
        fn add_action(&mut self, action: FfiRuleAction);
        // What's wrong with it, each as "Rule 2 (Bank): the rule has no
        // actions"; none: it can be saved.
        fn builder_problems(&self) -> Vec<String>;
    }

    extern "Rust" {
        // A folder the rules' first save makes, left out of the folder list.
        fn ffi_is_rules_folder(name: String, parent_id: String, role: String) -> bool;
        // For the Swift boundary tests (fixtures.rs, #33).
        fn ffi_fixture_rules() -> FfiRules;
    }
}

pub(in crate::bridge) use ffi_rules::{
    FfiActionKind, FfiCondition, FfiConditionField, FfiRuleAction, FfiRuleHead, FfiRuleScope,
    FfiRuleWhen, FfiRulesState, FfiSenderCheck, FfiTextTest,
};
