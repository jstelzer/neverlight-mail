use super::*;
use crate::engine::account_identity::ServerIdentity;
use crate::engine::config::ConfigNeedsInput;
use crate::engine::error::{Failure, Recovery};
use crate::engine::setup::verify::VerifyError;

const URL: &str = "https://jmap.example/session";

fn signed_in(addresses: &[&str]) -> Verified {
    Verified {
        sign_in: SignIn {
            jmap_url: URL.into(),
            credential: Credential::Token {
                username: "alice".into(),
                token: "secret".into(),
            },
        },
        identity: ServerIdentity {
            username: "alice@example.com".into(),
            account_id: "u1".into(),
        },
        username: "alice@example.com".into(),
        addresses: addresses.iter().map(|a| a.to_string()).collect(),
    }
}

/// A new account's form with the sign-in typed, submitted.
fn submitted() -> (SetupModel, SetupTransition) {
    let mut model = SetupModel::from_config_needs(&ConfigNeedsInput::FullSetup);
    for (field, value) in [
        (FieldId::JmapUrl, URL),
        (FieldId::Username, "alice"),
        (FieldId::Token, "secret"),
    ] {
        model.update(SetupInput::SetField(field, value.into()));
    }
    let transition = model.update(SetupInput::Submit);
    (model, transition)
}

#[test]
fn a_new_account_signs_in_before_anything_is_saved() {
    let (model, transition) = submitted();
    let SetupTransition::Verify(sign_in) = transition else {
        panic!("signs in first, got {transition:?}");
    };
    assert_eq!(sign_in.jmap_url, URL);
    assert!(matches!(
        sign_in.credential,
        Credential::Token { ref username, ref token } if username == "alice" && token == "secret"
    ));
    assert!(matches!(model.step, SetupStep::Verifying));
    // Nothing to edit, and another Submit doesn't sign in twice.
    assert!(model.editable_fields().is_empty());
    let mut model = model;
    assert!(matches!(
        model.update(SetupInput::Submit),
        SetupTransition::Continue
    ));
}

#[test]
fn a_missing_field_is_refused_without_signing_in() {
    let mut model = SetupModel::from_config_needs(&ConfigNeedsInput::FullSetup);
    model.update(SetupInput::SetField(FieldId::Username, "alice".into()));
    assert!(matches!(
        model.update(SetupInput::Submit),
        SetupTransition::Continue
    ));
    assert_eq!(model.error.as_deref(), Some("API token is required"));
    assert!(matches!(model.step, SetupStep::SignIn));
}

#[test]
fn the_server_fills_in_label_and_from() {
    let (mut model, _) = submitted();
    model.update(SetupInput::Verified(Ok(signed_in(&[
        "alice@example.com",
        "a@example.org",
    ]))));
    assert!(matches!(model.step, SetupStep::Confirm(_)));
    assert_eq!(model.label, "alice@example.com");
    assert_eq!(model.email, "alice@example.com, a@example.org");
    assert_eq!(model.editable_fields(), FieldId::CONFIRM);
    assert_eq!(model.active_field, FieldId::Label);
}

#[test]
fn what_was_typed_is_kept() {
    let (mut model, _) = submitted();
    model.label = "Work".into();
    model.email = "me@example.com".into();
    model.update(SetupInput::Verified(Ok(signed_in(&["alice@example.com"]))));
    assert_eq!(
        (model.label.as_str(), model.email.as_str()),
        ("Work", "me@example.com")
    );
}

#[test]
fn a_refused_sign_in_goes_back_with_the_reason() {
    let (mut model, _) = submitted();
    let refused = VerifyError::SignIn(Failure {
        recovery: Recovery::NeedsCredentials,
        message: "HTTP 401".into(),
    });
    model.update(SetupInput::Verified(Err(refused)));
    assert!(matches!(model.step, SetupStep::SignIn));
    assert_eq!(model.error.as_deref(), Some("Couldn't sign in: HTTP 401"));
}

#[test]
fn back_returns_to_signing_in_and_a_late_answer_is_dropped() {
    let (mut model, _) = submitted();
    model.update(SetupInput::Verified(Ok(signed_in(&[]))));
    model.update(SetupInput::Back);
    assert!(matches!(model.step, SetupStep::SignIn));
    assert_eq!(model.editable_fields(), FieldId::SIGN_IN);
    model.update(SetupInput::Verified(Ok(signed_in(&[]))));
    assert!(matches!(model.step, SetupStep::SignIn));
}

#[test]
fn a_browser_sign_in_signs_a_new_account_in_with_its_grant() {
    let mut model = SetupModel::from_config_needs(&ConfigNeedsInput::FullSetup);
    model.update(SetupInput::SetField(FieldId::JmapUrl, URL.into()));
    let grant = OAuthGrant {
        issuer: "https://auth.example".into(),
        client_id: "c".into(),
        resource: URL.into(),
        token_endpoint: "https://auth.example/token".into(),
        access_token: "at".into(),
        refresh_token: "rt".into(),
        scope: "urn:ietf:params:oauth:scope:mail".into(),
    };
    let transition = model.update(SetupInput::OAuthSignedIn(grant));
    let SetupTransition::Verify(sign_in) = transition else {
        panic!("signs in, got {transition:?}");
    };
    assert!(matches!(sign_in.credential, Credential::OAuth(ref g) if g.access_token == "at"));
    // No secret in what gets logged.
    let Credential::OAuth(grant) = sign_in.credential.clone() else {
        unreachable!("matched above");
    };
    let shown = format!("{sign_in:?} {:?}", SetupInput::OAuthSignedIn(grant));
    assert!(
        !shown.contains("\"at\"") && !shown.contains("rt"),
        "{shown}"
    );
}

#[test]
fn a_reauthorization_is_checked_before_it_is_saved() {
    let mut model = SetupModel::from_config_needs(&ConfigNeedsInput::OAuthReauth {
        account_id: "a".into(),
        label: "Mail".into(),
        jmap_url: URL.into(),
        username: "alice".into(),
        error: "expired".into(),
    });
    let grant = OAuthGrant {
        issuer: "https://auth.example".into(),
        client_id: "c".into(),
        resource: URL.into(),
        token_endpoint: "https://auth.example/token".into(),
        access_token: "access".into(),
        refresh_token: "refresh".into(),
        scope: "mail".into(),
    };
    let transition = model.update(SetupInput::OAuthSignedIn(grant));
    assert!(
        matches!(&transition, SetupTransition::VerifyReauth { account_id, .. } if account_id == "a"),
        "{transition:?}"
    );

    let refused = Err(VerifyError::Invalid("bob's mailbox".into()));
    let transition = model.update(SetupInput::ReauthVerified(refused));
    assert!(matches!(transition, SetupTransition::Continue));
    assert_eq!(model.error.as_deref(), Some("bob's mailbox"));
    assert!(matches!(model.step, SetupStep::SignIn), "can sign in again");
}
