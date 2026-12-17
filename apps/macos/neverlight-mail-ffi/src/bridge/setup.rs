//! Adding an account for Swift (#128): core's `setup::verify` signs it in
//! and says what the server suggests; `save_new_account` saves it with what
//! the user confirmed. Declared in `declarations/setup.rs`.

use super::error::guarded;
use neverlight_mail_core::setup::{
    self, AccountChoices, Credential, OAuthGrant, SignIn, Verified, parse_email_list,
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
        let FfiOAuthGrant {
            issuer,
            client_id,
            resource,
            token_endpoint,
            scope,
        } = grant;
        verify(SignIn {
            jmap_url,
            credential: Credential::OAuth(OAuthGrant {
                issuer,
                client_id,
                resource,
                token_endpoint,
                access_token,
                refresh_token,
                scope,
            }),
        })
        .await
    })
    .await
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

/// Boundary test (#33): the grant comes back as sent.
pub fn ffi_fixture_echo_oauth_grant(value: FfiOAuthGrant) -> FfiOAuthGrant {
    value
}
