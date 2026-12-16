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
    use form::{FormKey, NewField, NewForm, Sending, form_key};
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

// -- Editing an address's site and note (#250) --

#[test]
fn enter_edits_the_selected_address_and_does_nothing_with_none() {
    let list = list();
    let rows = rows(&list);
    assert_eq!(
        decide(KeyCode::Enter, &rows, Some("off"), None),
        Decision::Edit("off".into())
    );
    assert_eq!(decide(KeyCode::Enter, &[], None, None), Decision::Nothing);
}

/// The harness's app, its account's list known and open, `selected`
/// highlighted.
fn panel_open(selected: &str) -> App {
    let mut app = crate::app::test_support::app(vec![("a", Vec::new())]);
    let mut addresses = list();
    addresses[1].description = "Old note".into();
    app.accounts[0].masked = MaskedEmails::Known(addresses);
    app.masked_panel = Some(MaskedPanel::List(MaskedList {
        account_idx: 0,
        selected: Some(selected.into()),
        confirm_delete: None,
        changing: None,
        new: None,
    }));
    app
}

fn form(app: &App) -> Option<&NewForm> {
    match &app.masked_panel {
        Some(MaskedPanel::List(panel)) => panel.new.as_ref(),
        _ => None,
    }
}

fn edited(app: &mut App, id: &str, result: Result<Purpose, String>) {
    app.apply_masked_email(MaskedResult::Edited {
        account_idx: 0,
        id: id.into(),
        result,
        failure: None,
    });
}

#[tokio::test]
async fn enter_opens_the_form_filled_in_with_the_address() {
    let mut app = panel_open("off");
    app.handle_masked_key(KeyCode::Enter);
    let form = form(&app).expect("the form");
    assert_eq!(
        (form.site.as_str(), form.note.as_str()),
        ("a.example", "Old note")
    );
    assert_eq!(
        form.address,
        FormFor::Edit {
            id: "off".into(),
            email: "off@fm.com".into()
        }
    );
    assert_eq!(app.status, form::EDIT_KEYS);
}

#[tokio::test]
async fn a_saved_edit_closes_the_form_and_shows_the_new_site_and_note() {
    let mut app = panel_open("off");
    app.handle_masked_key(KeyCode::Enter);
    let purpose = Purpose::typed("", "Newsletter").expect("note");
    edited(&mut app, "off", Ok(purpose));

    assert!(form(&app).is_none());
    let off = app.accounts[0]
        .masked
        .list()
        .iter()
        .find(|m| m.id == "off")
        .expect("listed");
    assert_eq!(
        (off.for_domain.as_deref(), off.description.as_str()),
        (None, "Newsletter")
    );
    assert_eq!(off.state, MaskedState::Disabled, "only its purpose changes");
    assert_eq!(app.status, "Saved off@fm.com: Newsletter");
}

#[tokio::test]
async fn a_failed_edit_keeps_the_form_and_the_old_values() {
    let mut app = panel_open("off");
    app.handle_masked_key(KeyCode::Enter);
    if let Some(MaskedPanel::List(panel)) = &mut app.masked_panel {
        let form = panel.new.as_mut().expect("form");
        form.note = "Typed".into();
        form.sending = Sending::Yes;
    }
    edited(&mut app, "off", Err("refused".into()));

    let form = form(&app).expect("still open");
    assert_eq!((form.note.as_str(), form.sending), ("Typed", Sending::No));
    let off = &app.accounts[0].masked.list()[1];
    assert_eq!(off.description, "Old note");
    assert_eq!(app.status, "Couldn't save it: refused");
}

#[tokio::test]
async fn an_edit_landing_after_its_form_was_left_still_updates_the_list() {
    let mut app = panel_open("off");
    app.handle_masked_key(KeyCode::Enter);
    app.handle_masked_key(KeyCode::Esc);
    // Another address's form is open now.
    app.handle_masked_key(KeyCode::Char('k'));
    app.handle_masked_key(KeyCode::Enter);
    edited(
        &mut app,
        "off",
        Ok(Purpose::typed("b.example", "").expect("site")),
    );

    let shop_form = form(&app).expect("shop's form stays open");
    assert!(matches!(&shop_form.address, FormFor::Edit { id, .. } if id == "shop"));
    let off = &app.accounts[0].masked.list()[1];
    assert_eq!(off.for_domain.as_deref(), Some("https://b.example"));
}

/// #256: a refresh's read sent before a change, landing after it.
#[tokio::test]
async fn a_read_sent_before_a_change_doesnt_undo_it() {
    let mut app = panel_open("off");
    let before = list(); // what the server had when the read was sent
    let read = app.accounts[0].masked_reads.reading();

    // "off" enabled, and a new address made, while the read was out.
    app.apply_masked_email(MaskedResult::Changed {
        account_idx: 0,
        id: "off".into(),
        state: MaskedState::Enabled,
        result: Ok(()),
        failure: None,
    });
    app.apply_masked_email(MaskedResult::Created {
        account_idx: 0,
        result: Ok(masked(
            "made",
            "made@fm.com",
            Some("x.example"),
            MaskedState::Enabled,
        )),
        failure: None,
    });
    app.apply_masked_email(MaskedResult::Fetched {
        account_idx: 0,
        read,
        result: Ok(MaskedEmails::Known(before)),
    });

    let list = app.accounts[0].masked.list();
    let off = list.iter().find(|m| m.id == "off").expect("off");
    assert_eq!(off.state, MaskedState::Enabled, "the enable was undone");
    assert!(
        list.iter().any(|m| m.id == "made"),
        "the new address is gone"
    );
}

#[tokio::test]
async fn a_read_sent_after_the_last_change_replaces_the_list() {
    let mut app = panel_open("off");
    app.apply_masked_email(MaskedResult::Changed {
        account_idx: 0,
        id: "off".into(),
        state: MaskedState::Enabled,
        result: Ok(()),
        failure: None,
    });
    let read = app.accounts[0].masked_reads.reading();
    let newer = vec![masked("only", "only@fm.com", None, MaskedState::Enabled)];
    app.apply_masked_email(MaskedResult::Fetched {
        account_idx: 0,
        read,
        result: Ok(MaskedEmails::Known(newer)),
    });
    assert_eq!(
        ids(&app.accounts[0].masked.list().iter().collect::<Vec<_>>()),
        ["only"]
    );
}
