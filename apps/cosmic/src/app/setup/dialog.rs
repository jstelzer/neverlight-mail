//! The setup dialog's view. A new account signs in, then confirms the name
//! and addresses the server suggested (core `setup`); editing an account
//! and entering a new token are one step.

use cosmic::Element;
use cosmic::widget;

use neverlight_mail_core::config::DEFAULT_JMAP_SESSION_URL;
use neverlight_mail_core::setup::{FieldId, SetupModel, SetupRequest, SetupStep};

use crate::app::masked_email::ReauthReason;
use crate::app::{AppModel, MaskedEmails, MaskedMsg, Message, OAuthSetupPhase};

impl AppModel {
    pub(in crate::app) fn setup_dialog(&self) -> Element<'_, Message> {
        let model = self.setup();
        if let Some(question) = model.question() {
            return question_dialog(model, question);
        }
        let controls = match (&model.request, &model.step) {
            (SetupRequest::Reauth { .. }, _) => self.reauth_controls(model),
            (SetupRequest::Full, SetupStep::Confirm(verified)) => {
                confirm_controls(model, &verified.username)
            }
            (SetupRequest::Full, _) => self.sign_in_controls(model),
            // Asked above.
            (SetupRequest::ConfirmMailbox(_), _) => widget::Column::new().into(),
            (SetupRequest::TokenOnly { .. }, _) => widget::Column::new()
                .spacing(12)
                .push(self.token_input(model))
                .into(),
            (SetupRequest::Edit { account_id, .. }, _) => self.edit_controls(model, account_id),
        };

        let mut dialog = widget::dialog().title(model.title()).control(controls);
        dialog = match (&model.request, &model.step) {
            (SetupRequest::Reauth { .. } | SetupRequest::ConfirmMailbox(_), _) => dialog,
            // The browser is the easy path; a token signs in from its own button.
            (SetupRequest::Full, SetupStep::SignIn) => match self.oauth_phase {
                OAuthSetupPhase::Inactive => dialog.primary_action(
                    widget::button::suggested("Sign in with browser")
                        .on_press(Message::SetupOAuthStart),
                ),
                OAuthSetupPhase::Discovering => {
                    dialog.primary_action(widget::button::suggested("Signing in…"))
                }
            },
            (SetupRequest::Full, SetupStep::Verifying | SetupStep::ConfirmReauth(_)) => {
                dialog.primary_action(widget::button::suggested("Signing in…"))
            }
            (SetupRequest::Full, SetupStep::Confirm(_)) => dialog
                .primary_action(widget::button::suggested("Save").on_press(Message::SetupSubmit))
                .tertiary_action(widget::button::text("Back").on_press(Message::SetupBack)),
            (SetupRequest::TokenOnly { .. } | SetupRequest::Edit { .. }, _) => dialog
                .primary_action(widget::button::suggested("Save").on_press(Message::SetupSubmit)),
        };
        dialog = dialog
            .secondary_action(widget::button::standard("Cancel").on_press(Message::SetupCancel));
        if let Some(err) = model.error.as_deref() {
            dialog = dialog.body(err);
        }
        dialog.into()
    }

    /// The browser sign-in button: re-authorizing, or a new account's first step.
    fn browser_button(&self, label: &'static str) -> Element<'_, Message> {
        match self.oauth_phase {
            OAuthSetupPhase::Inactive => widget::button::standard(label)
                .on_press(Message::SetupOAuthStart)
                .into(),
            OAuthSetupPhase::Discovering => widget::button::standard("Signing in…").into(),
        }
    }

    fn reauth_controls<'a>(&'a self, model: &'a SetupModel) -> Element<'a, Message> {
        widget::Column::new()
            .spacing(12)
            .push(widget::text::body(format!("Account: {}", model.label)))
            .push(widget::text::body(format!("Server: {}", model.jmap_url)))
            .push(widget::text::body(format!("Username: {}", model.username)))
            .push(widget::text::caption(match self.reauth_reason {
                ReauthReason::Expired => {
                    "Your authorization has expired. Sign in again to reconnect."
                }
                ReauthReason::MaskedEmail => {
                    "Sign in again to use Masked Email. This account signed in before the app \
                     asked for it; mail keeps working either way."
                }
            }))
            .push(self.browser_button("Sign in with browser"))
            .into()
    }

    /// Step one: the server and how to sign in.
    fn sign_in_controls<'a>(&'a self, model: &'a SetupModel) -> Element<'a, Message> {
        let signing_in = matches!(model.step, SetupStep::Verifying);
        let input = |placeholder, value, label, on_input: fn(String) -> Message| {
            let field = widget::text_input(placeholder, value).label(label);
            match signing_in {
                true => field,
                false => field.on_input(on_input),
            }
        };
        widget::Column::new()
            .spacing(12)
            .push(input(
                DEFAULT_JMAP_SESSION_URL,
                &model.jmap_url,
                "JMAP Session URL",
                Message::SetupJmapUrlChanged,
            ))
            .push(widget::text::caption(
                "Sign in with your browser, or with an API token or app password:",
            ))
            .push(input(
                "you@example.com",
                &model.username,
                "Username",
                Message::SetupUsernameChanged,
            ))
            .push(self.token_input(model))
            .push(match signing_in {
                true => widget::button::standard("Sign in with token"),
                false => {
                    widget::button::standard("Sign in with token").on_press(Message::SetupSubmit)
                }
            })
            .into()
    }

    fn token_input<'a>(&'a self, model: &'a SetupModel) -> Element<'a, Message> {
        widget::text_input::secure_input(
            "API token / app password",
            &model.token,
            Some(Message::SetupPasswordVisibilityToggled),
            !self.setup_password_visible,
        )
        .label("Token")
        .on_input(Message::SetupTokenChanged)
        .into()
    }

    /// Core decides what an edit can change (`editable_fields`): for an
    /// account that signs in through the browser, not its server, username
    /// or token (#154). Those show, disabled.
    fn edit_controls<'a>(
        &'a self,
        model: &'a SetupModel,
        account_id: &'a str,
    ) -> Element<'a, Message> {
        let editable = |field| !model.is_readonly(field);
        let mut url =
            widget::text_input(DEFAULT_JMAP_SESSION_URL, &model.jmap_url).label("JMAP Session URL");
        if editable(FieldId::JmapUrl) {
            url = url.on_input(Message::SetupJmapUrlChanged);
        }
        let mut username = widget::text_input("you@example.com", &model.username).label("Username");
        if editable(FieldId::Username) {
            username = username.on_input(Message::SetupUsernameChanged);
        }
        let mut column = widget::Column::new()
            .spacing(12)
            .push(
                widget::text_input("Account name (e.g. Work)", &model.label)
                    .label("Label")
                    .on_input(Message::SetupLabelChanged),
            )
            .push(url)
            .push(username);
        column = match editable(FieldId::Token) {
            true => column.push(self.token_input(model)),
            false => column.push(widget::text::caption(
                "This account signs in through the browser, which decides its server and \
                 username. To change them, remove the account and add it again.",
            )),
        };
        // Signed in before the app asked for Masked Email (#177): offer it.
        let sign_in_again = self
            .account_index(account_id)
            .is_some_and(|i| matches!(self.accounts[i].masked, MaskedEmails::SignInAgain));
        if sign_in_again {
            column = column
                .push(widget::text::caption(
                    "Sign in again to use Masked Email; mail keeps working either way.",
                ))
                .push(widget::button::standard("Sign in with browser").on_press(
                    Message::MaskedEmail(MaskedMsg::SignInAgain(account_id.to_string())),
                ));
        }
        column
            .push(addresses_input(model))
            .push(
                widget::button::destructive("Delete Account")
                    .on_press(Message::RequestDeleteAccount(account_id.to_string())),
            )
            .into()
    }
}

/// Whether the mailbox a sign-in opened is the account's: nothing is synced
/// or sent until the user says yes.
fn question_dialog(model: &SetupModel, question: String) -> Element<'_, Message> {
    let mut column = widget::Column::new()
        .spacing(12)
        .push(widget::text::body(question));
    if let Some(error) = model.error.as_deref() {
        column = column.push(widget::text::body(error));
    }
    widget::dialog()
        .title(model.title())
        .control(column)
        .primary_action(widget::button::suggested("Yes, It's Mine").on_press(Message::SetupSubmit))
        .secondary_action(widget::button::standard("Cancel").on_press(Message::SetupCancel))
        .into()
}

/// Step two: what the server said, to confirm.
fn confirm_controls<'a>(model: &'a SetupModel, signed_in_as: &str) -> Element<'a, Message> {
    widget::Column::new()
        .spacing(12)
        .push(widget::text::body(format!("Signed in as {signed_in_as}")))
        .push(
            widget::text_input("Account name (e.g. Work)", &model.label)
                .label("Label")
                .on_input(Message::SetupLabelChanged),
        )
        .push(addresses_input(model))
        .push(widget::text::caption(
            "The addresses you send as; the first is the default From.",
        ))
        .into()
}

fn addresses_input(model: &SetupModel) -> Element<'_, Message> {
    widget::text_input("you@example.com, alias@example.com", &model.email)
        .label("Email addresses (comma-separated)")
        .on_input(Message::SetupEmailAddressesChanged)
        .into()
}
