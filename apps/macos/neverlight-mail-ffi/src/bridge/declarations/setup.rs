//! Adding an account (#128): sign in first (`ffi_setup_verify`, or with a
//! browser sign-in's grant), show what the server suggested, then save
//! (`ffi_setup_save`). Core's `setup::verify` and `save_new_account` do
//! the work, in `bridge/setup.rs`.

use super::super::*;
use super::ffi::FfiError;

#[swift_bridge::bridge]
mod ffi_setup {
    #[swift_bridge(already_declared)]
    enum FfiError {}

    // Where a browser sign-in's grant came from (its tokens go separately).
    #[swift_bridge(swift_repr = "struct")]
    struct FfiOAuthGrant {
        issuer: String,
        client_id: String,
        resource: String,
        token_endpoint: String,
        // What it granted (FfiTokenResult.scope, #176).
        scope: String,
    }

    // The account just saved.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiSavedAccount {
        account_id: String,
    }

    extern "Rust" {
        // A signed-in account, not saved yet. It holds the credential, which
        // never crosses to Swift.
        type FfiVerifiedAccount;

        // Who the server says signed in.
        fn username(&self) -> String;
        // The addresses it sends as, to fill in From; may be empty.
        fn addresses(&self) -> Vec<String>;

        // Sign in with an API token or app password. Fails (nothing saved)
        // on a wrong URL or token, or an account already set up.
        async fn ffi_setup_verify(
            jmap_url: String,
            username: String,
            token: String,
        ) -> Result<FfiVerifiedAccount, FfiError>;
        // Sign in with a browser sign-in's grant and tokens.
        async fn ffi_setup_verify_oauth(
            jmap_url: String,
            grant: FfiOAuthGrant,
            access_token: String,
            refresh_token: String,
        ) -> Result<FfiVerifiedAccount, FfiError>;
        // Save it with the label and From addresses (comma-separated, the
        // first the default) the user confirmed. Its own result type: a
        // Result the main bridge declares (String, ()) can't be declared
        // again here, or its C type is redefined.
        fn ffi_setup_save(
            account: &FfiVerifiedAccount,
            label: String,
            addresses: String,
        ) -> Result<FfiSavedAccount, FfiError>;

        // Boundary test (#33): the grant, round-tripped.
        fn ffi_fixture_echo_oauth_grant(value: FfiOAuthGrant) -> FfiOAuthGrant;
    }

    // What removing an account left.
    enum FfiRemoval {
        Done,
        // The account is gone, but not all its mail stored here: the next
        // connect tries again (ffi_finish_removals).
        CleanupPending,
    }

    extern "Rust" {
        // Remove an account: its entry, credential and cached mail. An error
        // means it's still configured.
        async fn ffi_remove_account(account_id: String) -> Result<FfiRemoval, FfiError>;
        // Clean what earlier removals couldn't.
        async fn ffi_finish_removals() -> Result<FfiRemoval, FfiError>;

        // The user said yes to FfiError.ConfirmMailbox's question, which had this
        // confirmation_id. Fails if a later connect found another mailbox.
        fn ffi_confirm_mailbox(
            account_id: String,
            confirmation_id: String,
        ) -> Result<FfiSavedAccount, FfiError>;

        // Boundary test (#33).
        fn ffi_fixture_echo_removal(value: FfiRemoval) -> FfiRemoval;
    }

    extern "Rust" {
        // A re-authorization that opened the account's own mailbox, not
        // saved yet. It holds the credential, as FfiVerifiedAccount does.
        type FfiVerifiedReauth;

        // Check whose mailbox a browser re-authorization opens. Fails
        // (nothing saved, the old grant kept) if it isn't the account's.
        async fn ffi_reauth_verify(
            account_id: String,
            grant: FfiOAuthGrant,
            access_token: String,
            refresh_token: String,
        ) -> Result<FfiVerifiedReauth, FfiError>;
        // What to ask before saving, if nothing says the mailbox is the
        // account's; saving fails until ffi_reauth_confirm.
        fn question(&self) -> Option<String>;
        // The same, once the user said yes to its question.
        fn ffi_reauth_confirm(reauth: &FfiVerifiedReauth) -> FfiVerifiedReauth;
        // Replace the account's grant with it.
        fn ffi_reauth_save(reauth: &FfiVerifiedReauth) -> Result<FfiSavedAccount, FfiError>;
    }
}

pub(in crate::bridge) use ffi_setup::{FfiOAuthGrant, FfiRemoval, FfiSavedAccount};
