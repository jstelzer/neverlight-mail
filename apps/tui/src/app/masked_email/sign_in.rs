//! The sign-in offer's second half (#176, #177): after `Enter` left the
//! screen for the browser, the new grant goes to the account, which
//! connects again with it.

use neverlight_mail_core::config::AuthMethod;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::session::JmapSession;
use neverlight_mail_core::setup::OAuthGrant;

use super::{MaskedEmails, MaskedPanel};
use crate::app::{App, BgResult};

impl App {
    /// After the sign-in `Enter` asked for (`AppEvent::SignInAgain`): the
    /// new grant, saved by core's `save_reauth`, or why it failed. The
    /// account connects again with it at once, and its folders' load reads
    /// Masked Email again.
    pub fn signed_in_again(&mut self, account_idx: usize, result: Result<OAuthGrant, String>) {
        let grant = match result {
            Ok(grant) => grant,
            Err(why) => {
                self.status = format!("Sign-in failed: {why}");
                if let Some(MaskedPanel::SignInOffer { failed, .. }) = self.masked_panel.as_mut() {
                    *failed = Some(why);
                }
                return;
            }
        };
        self.masked_panel = None;
        let Some(acct) = self.accounts.get_mut(account_idx) else {
            return;
        };
        acct.config.auth = AuthMethod::OAuth {
            issuer: grant.issuer,
            client_id: grant.client_id,
            token_endpoint: grant.token_endpoint,
            refresh_token: grant.refresh_token,
            access_token: Some(grant.access_token),
            resource: grant.resource,
            scope: Some(grant.scope),
        };
        acct.client = None;
        acct.masked = MaskedEmails::Unknown;
        acct.reconnect_attempts = 0;
        self.status = format!("{}: signed in again; connecting…", acct.config.label);
        if let Some(handle) = self.reconnect_tasks.remove(&account_idx) {
            handle.abort();
        }
        let config = acct.config.clone();
        let tx = self.bg_tx.clone();
        let handle = tokio::spawn(async move {
            let result = JmapSession::connect(&config)
                .await
                .map(|(_session, client)| client)
                .map_err(Failure::from);
            let _ = tx.send(BgResult::Reconnected {
                account_idx,
                result,
            });
        });
        self.reconnect_tasks.insert(account_idx, handle);
    }
}
