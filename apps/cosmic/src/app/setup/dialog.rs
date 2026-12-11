//! The setup dialog's view.

use cosmic::Element;
use cosmic::widget;

use neverlight_mail_core::config::DEFAULT_JMAP_SESSION_URL;
use neverlight_mail_core::setup::SetupRequest;

use crate::app::{AppModel, Message, OAuthSetupPhase};

impl AppModel {
    pub(in crate::app) fn setup_dialog(&self) -> Element<'_, Message> {
        let model = self.setup();
        let mut controls = widget::Column::new().spacing(12);

        let title = model.title();
        let is_token_only = matches!(model.request, SetupRequest::TokenOnly { .. });
        let is_reauth = model.is_reauth();

        if is_reauth {
            // Reauth: show read-only account info + prominent OAuth button
            controls = controls.push(widget::text::body(format!("Account: {}", model.label)));
            controls = controls.push(widget::text::body(format!("Server: {}", model.jmap_url)));
            controls = controls.push(widget::text::body(format!("Username: {}", model.username)));
            controls = controls.push(widget::text::caption(
                "Your authorization has expired. Sign in again to reconnect.",
            ));

            let oauth_label = match self.oauth_phase {
                OAuthSetupPhase::Inactive => "Re-authorize with browser",
                OAuthSetupPhase::Discovering => "Signing in...",
            };
            let oauth_enabled = self.oauth_phase == OAuthSetupPhase::Inactive;
            let mut oauth_btn = widget::button::suggested(oauth_label);
            if oauth_enabled {
                oauth_btn = oauth_btn.on_press(Message::SetupOAuthStart);
            }
            controls = controls.push(oauth_btn);
        } else if !is_token_only {
            controls = controls.push(
                widget::text_input("Account name (e.g. Work)", &model.label)
                    .label("Label")
                    .on_input(Message::SetupLabelChanged),
            );

            controls = controls
                .push(
                    widget::text_input(DEFAULT_JMAP_SESSION_URL, &model.jmap_url)
                        .label("JMAP Session URL")
                        .on_input(Message::SetupJmapUrlChanged),
                )
                .push(
                    widget::text_input("you@example.com", &model.username)
                        .label("Username")
                        .on_input(Message::SetupUsernameChanged),
                );

            // OAuth sign-in button
            let oauth_label = match self.oauth_phase {
                OAuthSetupPhase::Inactive => "Sign in with browser",
                OAuthSetupPhase::Discovering => "Signing in...",
            };
            let oauth_enabled = self.oauth_phase == OAuthSetupPhase::Inactive;
            let mut oauth_btn = widget::button::standard(oauth_label);
            if oauth_enabled {
                oauth_btn = oauth_btn.on_press(Message::SetupOAuthStart);
            }
            controls = controls.push(oauth_btn);

            // Divider text
            controls = controls.push(widget::text::caption(
                "— or enter an app password manually —",
            ));
        }

        if !is_reauth {
            controls = controls.push(
                widget::text_input::secure_input(
                    "API token / app password",
                    &model.token,
                    Some(Message::SetupPasswordVisibilityToggled),
                    !self.setup_password_visible,
                )
                .label("Token")
                .on_input(Message::SetupTokenChanged),
            );
        }

        if !is_token_only && !is_reauth {
            controls = controls.push(
                widget::text_input("you@example.com, alias@example.com", &model.email)
                    .label("Email addresses (comma-separated)")
                    .on_input(Message::SetupEmailAddressesChanged),
            );

            if let SetupRequest::Edit { account_id } = &model.request {
                controls = controls.push(
                    widget::button::destructive("Delete Account")
                        .on_press(Message::RequestDeleteAccount(account_id.clone())),
                );
            }
        }

        let error_text = self.oauth_error.as_deref().or(model.error.as_deref());

        let mut dialog = widget::dialog().title(title).control(controls);

        if !is_reauth {
            dialog = dialog.primary_action(
                widget::button::suggested("Connect").on_press(Message::SetupSubmit),
            );
        }
        dialog = dialog
            .secondary_action(widget::button::standard("Cancel").on_press(Message::SetupCancel));

        if let Some(err) = error_text {
            dialog = dialog.body(err);
        }

        dialog.into()
    }
}
