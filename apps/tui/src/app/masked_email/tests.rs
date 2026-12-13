use super::*;

fn masked(id: &str, email: &str, site: Option<&str>, state: MaskedState) -> MaskedEmail {
    MaskedEmail {
        id: id.into(),
        email: email.into(),
        state,
        for_domain: site.map(|s| format!("https://{s}")),
        description: String::new(),
        created_by: String::new(),
        created_at: None,
        last_message_at: None,
    }
}

fn list() -> Vec<MaskedEmail> {
    vec![
        masked(
            "gone",
            "gone@fm.com",
            Some("old.example"),
            MaskedState::Deleted,
        ),
        masked(
            "off",
            "off@fm.com",
            Some("a.example"),
            MaskedState::Disabled,
        ),
        masked(
            "shop",
            "shop@fm.com",
            Some("shop.example"),
            MaskedState::Enabled,
        ),
        masked(
            "new",
            "new@fm.com",
            Some("bank.example"),
            MaskedState::Pending,
        ),
    ]
}

fn ids(rows: &[&MaskedEmail]) -> Vec<String> {
    rows.iter().map(|m| m.id.clone()).collect()
}

#[test]
fn what_still_gets_mail_comes_first_then_disabled_then_deleted() {
    let list = list();
    assert_eq!(ids(&rows(&list)), ["new", "shop", "off", "gone"]);
}

#[test]
fn a_message_line_names_the_site_and_what_happens_to_its_mail() {
    let off = masked(
        "off",
        "off@fm.com",
        Some("a.example"),
        MaskedState::Disabled,
    );
    assert_eq!(
        sent_to_line(&off),
        "To: your masked address for a.example (off: mail to Trash; M)"
    );
    let bare = masked("b", "b@fm.com", None, MaskedState::Enabled);
    assert!(
        sent_to_line(&bare).contains("no site given"),
        "{}",
        sent_to_line(&bare)
    );
}

#[test]
fn arrows_move_within_the_list() {
    let list = list();
    let rows = rows(&list);
    let down = decide(KeyCode::Down, &rows, Some("new"), None);
    assert_eq!(down, Decision::Select("shop".into()));
    assert_eq!(
        decide(KeyCode::Down, &rows, Some("gone"), None),
        Decision::Select("gone".into())
    );
    assert_eq!(
        decide(KeyCode::Up, &rows, Some("new"), None),
        Decision::Select("new".into())
    );
}

#[test]
fn delete_asks_first_and_another_key_cancels() {
    let list = list();
    let rows = rows(&list);
    let first = decide(KeyCode::Char('x'), &rows, Some("shop"), None);
    assert_eq!(
        first,
        Decision::Confirm {
            id: "shop".into(),
            email: "shop@fm.com".into()
        }
    );
    assert_eq!(
        decide(KeyCode::Char('x'), &rows, Some("shop"), Some("shop")),
        Decision::Change {
            id: "shop".into(),
            email: "shop@fm.com".into(),
            state: MaskedState::Deleted
        }
    );
    // Confirmed for another address: asks again for this one.
    assert!(matches!(
        decide(KeyCode::Char('x'), &rows, Some("off"), Some("shop")),
        Decision::Confirm { .. }
    ));
}

#[test]
fn disable_and_enable_need_no_confirmation_and_a_no_op_says_so() {
    let list = list();
    let rows = rows(&list);
    assert_eq!(
        decide(KeyCode::Char('d'), &rows, Some("shop"), None),
        Decision::Change {
            id: "shop".into(),
            email: "shop@fm.com".into(),
            state: MaskedState::Disabled
        }
    );
    assert_eq!(
        decide(KeyCode::Char('d'), &rows, Some("off"), None),
        Decision::Already {
            email: "off@fm.com".into(),
            state: MaskedState::Disabled
        }
    );
    assert!(matches!(
        decide(KeyCode::Char('e'), &rows, Some("gone"), None),
        Decision::Change {
            state: MaskedState::Enabled,
            ..
        }
    ));
}

#[test]
fn esc_closes_and_an_empty_list_does_nothing() {
    assert_eq!(decide(KeyCode::Esc, &[], None, None), Decision::Close);
    assert_eq!(
        decide(KeyCode::Char('d'), &[], None, None),
        Decision::Nothing
    );
    assert_eq!(decide(KeyCode::Down, &[], None, None), Decision::Nothing);
}

#[test]
fn n_opens_the_new_address_form_even_with_no_addresses() {
    assert_eq!(decide(KeyCode::Char('n'), &[], None, None), Decision::New);
}

#[test]
fn the_form_types_into_the_field_tab_switches_and_enter_makes_it() {
    use create::{FormKey, NewField, NewForm, Sending, form_key};
    let mut form = NewForm::default();
    for c in "shop.example".chars() {
        assert_eq!(form_key(&mut form, KeyCode::Char(c)), FormKey::Edited);
    }
    form_key(&mut form, KeyCode::Backspace);
    form_key(&mut form, KeyCode::Tab);
    assert_eq!(form.field, NewField::Note);
    // Letters the list uses as keys are text here.
    for c in "dex".chars() {
        form_key(&mut form, KeyCode::Char(c));
    }
    assert_eq!(
        (form.site.as_str(), form.note.as_str()),
        ("shop.exampl", "dex")
    );
    assert_eq!(form_key(&mut form, KeyCode::Enter), FormKey::Make);

    form.sending = Sending::Yes;
    assert_eq!(form_key(&mut form, KeyCode::Char('z')), FormKey::Edited);
    assert_eq!(form.note, "dex", "nothing is typed while it's being made");
    assert_eq!(form_key(&mut form, KeyCode::Esc), FormKey::Back);
}
