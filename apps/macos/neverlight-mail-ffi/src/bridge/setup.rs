//! Adding an account for Swift (#128): core's `setup::verify` signs it in
//! and says what the server suggests; `save_new_account` saves it with what
//! the user confirmed. Declared in `declarations/setup.rs`.

use super::error::guarded;
use neverlight_mail_core::account_identity::confirm_mailbox;
use neverlight_mail_core::setup::{
    self, AccountChoices, Credential, OAuthGrant, SignIn, Verified, VerifiedReauth,
    parse_email_list,
};

use super::declarations::{FfiOAuthGrant, FfiSavedAccount};
use super::ffi::FfiError;

/// A signed-in account, not saved yet: Swift holds it between the steps.
pub struct FfiVerifiedAccount {
    verified: Verified,
}

impl FfiVerifiedAccount {
    pub fn username(&self) -> String {
        self.verified.username.clone()
    }

    pub fn addresses(&self) -> Vec<String> {
        self.verified.addresses.clone()
    }
}

pub async fn ffi_setup_verify(
    jmap_url: String,
    username: String,
    token: String,
) -> Result<FfiVerifiedAccount, FfiError> {
    guarded(async move {
        verify(SignIn {
            jmap_url,
            credential: Credential::Token { username, token },
        })
        .await
    })
    .await
}

pub async fn ffi_setup_verify_oauth(
    jmap_url: String,
    grant: FfiOAuthGrant,
    access_token: String,
    refresh_token: String,
) -> Result<FfiVerifiedAccount, FfiError> {
    guarded(async move {
        verify(SignIn {
            jmap_url,
            credential: Credential::OAuth(core_grant(grant, access_token, refresh_token)),
        })
        .await
    })
    .await
}

fn core_grant(grant: FfiOAuthGrant, access_token: String, refresh_token: String) -> OAuthGrant {
    let FfiOAuthGrant {
        issuer,
        client_id,
        resource,
        token_endpoint,
        scope,
    } = grant;
    OAuthGrant {
        issuer,
        client_id,
        resource,
        token_endpoint,
        access_token,
        refresh_token,
        scope,
    }
}

async fn verify(sign_in: SignIn) -> Result<FfiVerifiedAccount, FfiError> {
    match setup::verify(sign_in).await {
        Ok(verified) => Ok(FfiVerifiedAccount { verified }),
        Err(e) => Err(e.to_string().into()),
    }
}

pub fn ffi_setup_save(
    account: &FfiVerifiedAccount,
    label: String,
    addresses: String,
) -> Result<FfiSavedAccount, FfiError> {
    let choices = AccountChoices {
        label,
        addresses: parse_email_list(&addresses),
        history_sync: Default::default(),
    };
    let account_id = setup::save_new_account(account.verified.clone(), choices)?;
    Ok(FfiSavedAccount { account_id })
}

/// A checked re-authorization, not saved yet.
pub struct FfiVerifiedReauth {
    account_id: String,
    reauth: VerifiedReauth,
}

/// Check a browser re-authorization. It starts like a new sign-in
/// (`ffi_oauth_start`): the old client id isn't reused, since -08 §4.5 has
/// the client register again whenever it signs in again. So the account
/// keeps everything but its grant, which is replaced whole.
pub async fn ffi_reauth_verify(
    account_id: String,
    grant: FfiOAuthGrant,
    access_token: String,
    refresh_token: String,
) -> Result<FfiVerifiedReauth, FfiError> {
    guarded(async move {
        let grant = core_grant(grant, access_token, refresh_token);
        match setup::verify_reauth(&account_id, grant).await {
            Ok(reauth) => Ok(FfiVerifiedReauth { account_id, reauth }),
            Err(e) => Err(e.to_string().into()),
        }
    })
    .await
}

impl FfiVerifiedReauth {
    pub fn question(&self) -> Option<String> {
        self.reauth.question()
    }
}

pub fn ffi_reauth_confirm(reauth: &FfiVerifiedReauth) -> FfiVerifiedReauth {
    FfiVerifiedReauth {
        account_id: reauth.account_id.clone(),
        reauth: reauth.reauth.clone().confirmed(),
    }
}

/// The user said yes to the question a connect stopped to ask.
pub fn ffi_confirm_mailbox(
    account_id: String,
    confirmation_id: String,
) -> Result<FfiSavedAccount, FfiError> {
    confirm_mailbox(&account_id, &confirmation_id)?;
    Ok(FfiSavedAccount { account_id })
}

pub fn ffi_reauth_save(reauth: &FfiVerifiedReauth) -> Result<FfiSavedAccount, FfiError> {
    setup::save_reauth(reauth.reauth.clone())?;
    Ok(FfiSavedAccount {
        account_id: reauth.account_id.clone(),
    })
}

/// Boundary test (#33): the grant comes back as sent.
pub fn ffi_fixture_echo_oauth_grant(value: FfiOAuthGrant) -> FfiOAuthGrant {
    value
}
