//! Browser sign-in during setup: run the OAuth flow and hand its grant to
//! the setup model, which signs a new account in with it or saves a
//! re-authorization (core `setup`).

use cosmic::app::Task;

use neverlight_mail_core::setup::OAuthGrant;
use neverlight_mail_oauth::{AppInfo, OAuthRedirectHandler};

use crate::app::{AppModel, Message, OAuthSetupPhase};

impl AppModel {
    /// Start the OAuth flow: discover, register, browser, token exchange.
    pub(super) fn handle_oauth_start(&mut self) -> Task<Message> {
        let jmap_url = self.setup().jmap_url.trim().to_string();
        if !jmap_url.starts_with("https://") {
            self.setup_mut().error = Some("JMAP URL required for browser sign-in".into());
            return Task::none();
        }
        self.oauth_phase = OAuthSetupPhase::Discovering;
        self.setup_mut().error = None;

        cosmic::task::future(async move {
            let grant: Result<OAuthGrant, String> = async {
                // Bind redirect listener first (OS-assigned port)
                let redirect = neverlight_mail_oauth::LocalServerRedirect::bind("Neverlight Mail")
                    .await
                    .map_err(|e| e.to_string())?;
                let app_info = AppInfo {
                    client_name: "Neverlight Mail".into(),
                    client_uri: "https://neverlight.com".into(),
                    software_id: "com.neverlight.email".into(),
                    software_version: env!("CARGO_PKG_VERSION").into(),
                    redirect_uri: redirect.redirect_uri(),
                };
                let flow = neverlight_mail_oauth::OAuthFlow::discover_and_register(
                    &jmap_url,
                    &app_info,
                    neverlight_mail_core::session::SIGN_IN_SCOPES,
                )
                .await
                .map_err(|e| e.to_string())?;
                // Open browser and wait for authorization
                let token_set = flow.authorize(&redirect).await.map_err(|e| e.to_string())?;
                let refresh_token = token_set
                    .refresh_token
                    .ok_or_else(|| "The server did not return a refresh token".to_string())?;
                Ok(OAuthGrant {
                    issuer: flow.issuer().to_string(),
                    client_id: flow.client_id().to_string(),
                    resource: flow.resource().to_string(),
                    token_endpoint: flow.token_endpoint().to_string(),
                    access_token: token_set.access_token,
                    refresh_token,
                    scope: token_set.scope,
                })
            }
            .await;
            Message::SetupOAuthSignedIn(grant)
        })
    }
}
