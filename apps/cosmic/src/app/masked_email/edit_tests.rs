use cosmic::app::Core;
use neverlight_mail_core::config::{
    AccountCapabilities, AccountConfig, AuthMethod, HistorySync, LayoutConfig,
};
use neverlight_mail_core::masked_email::{MaskedEmail, MaskedState, Purpose};
use neverlight_mail_core::store::CacheHandle;

use super::super::{Editing, MaskedEmails, MaskedMsg, Sending};
use crate::app::{AccountState, AppModel};

fn masked(id: &str, site: &str, note: &str) -> MaskedEmail {
    MaskedEmail {
        id: id.into(),
        email: format!("{id}@fm.com"),
        state: MaskedState::Disabled,
        for_domain: Some(format!("https://{site}")),
        description: note.into(),
        created_by: String::new(),
        created_at: None,
        last_message_at: None,
    }
}

/// An account `a` with two masked addresses, its dialog open.
fn model() -> AppModel {
    let cache = CacheHandle::open_in_memory().ok();
    let mut app = AppModel::build(Core::default(), cache, &LayoutConfig::default());
    let mut account = AccountState::new(AccountConfig {
        id: "a".into(),
        label: "a".into(),
        jmap_url: String::new(),
        username: "a".into(),
        auth: AuthMethod::AppPassword {
            token: String::new(),
        },
        email_addresses: Vec::new(),
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
    });
    account.masked = MaskedEmails::Known(vec![
        masked("shop", "shop.example", "Orders"),
        masked("news", "news.example", ""),
    ]);
    app.accounts.push(account);
    let _ = app.handle_masked_email(MaskedMsg::Open("a".into(), None));
    app
}

fn editing(app: &AppModel) -> Option<&Editing> {
    app.masked_dialog.as_ref()?.editing.as_ref()
}

fn address<'a>(app: &'a AppModel, id: &str) -> &'a MaskedEmail {
    let found = app.accounts[0].masked.list().iter().find(|m| m.id == id);
    found.expect("listed")
}

fn edited(app: &mut AppModel, id: &str, result: Result<Purpose, String>) {
    let _ = app.handle_masked_email(MaskedMsg::Edited {
        account_id: "a".into(),
        id: id.into(),
        result,
        failure: None,
    });
}

#[test]
fn edit_fills_in_the_addresss_site_and_note() {
    let mut app = model();
    let _ = app.handle_masked_email(MaskedMsg::Edit("shop".into()));
    assert_eq!(
        editing(&app),
        Some(&Editing {
            id: "shop".into(),
            site: "shop.example".into(),
            note: "Orders".into(),
            sending: Sending::No,
        })
    );
}

#[test]
fn a_saved_edit_closes_the_fields_and_lists_the_new_purpose() {
    let mut app = model();
    let _ = app.handle_masked_email(MaskedMsg::Edit("shop".into()));
    edited(
        &mut app,
        "shop",
        Purpose::typed("", "Receipts").map_err(|e| e.to_string()),
    );

    assert_eq!(editing(&app), None);
    let shop = address(&app, "shop");
    assert_eq!(
        (shop.for_domain.as_deref(), shop.description.as_str()),
        (None, "Receipts")
    );
    assert_eq!(
        shop.state,
        MaskedState::Disabled,
        "only its purpose changes"
    );
    assert_eq!(app.status_message, "Saved shop@fm.com: Receipts");
}

#[test]
fn a_failed_edit_keeps_what_was_typed_and_says_why() {
    let mut app = model();
    let _ = app.handle_masked_email(MaskedMsg::Edit("shop".into()));
    let _ = app.handle_masked_email(MaskedMsg::EditNoteChanged("Typed".into()));
    if let Some(e) = app.masked_dialog.as_mut().and_then(|d| d.editing.as_mut()) {
        e.sending = Sending::Yes;
    }
    // Typing while it's sent changes nothing.
    let _ = app.handle_masked_email(MaskedMsg::EditNoteChanged("Lost".into()));
    edited(&mut app, "shop", Err("refused".into()));

    let fields = editing(&app).expect("still open");
    assert_eq!(
        (fields.note.as_str(), fields.sending),
        ("Typed", Sending::No)
    );
    assert_eq!(address(&app, "shop").description, "Orders");
    let error = app.masked_dialog.as_ref().and_then(|d| d.error.as_deref());
    assert_eq!(error, Some("Couldn't save it: refused"));
}

#[test]
fn an_edit_landing_while_another_address_is_edited_leaves_its_fields() {
    let mut app = model();
    let _ = app.handle_masked_email(MaskedMsg::Edit("news".into()));
    edited(
        &mut app,
        "shop",
        Purpose::typed("b.example", "").map_err(|e| e.to_string()),
    );

    assert_eq!(editing(&app).map(|e| e.id.as_str()), Some("news"));
    assert_eq!(
        address(&app, "shop").for_domain.as_deref(),
        Some("https://b.example")
    );
}

#[test]
fn a_bad_site_is_refused_before_anything_is_sent() {
    let mut app = model();
    let _ = app.handle_masked_email(MaskedMsg::Edit("shop".into()));
    let _ = app.handle_masked_email(MaskedMsg::EditSiteChanged("not a site".into()));
    let _ = app.handle_masked_email(MaskedMsg::SaveEdit);

    assert_eq!(editing(&app).map(|e| e.sending), Some(Sending::No));
    let error = app.masked_dialog.as_ref().and_then(|d| d.error.as_deref());
    assert_eq!(error, Some("\"not a site\" isn't a site (example.com)"));
}

/// #256: a refresh's read sent before a change, landing after it.
#[test]
fn a_read_sent_before_a_change_doesnt_undo_it() {
    let mut app = model();
    let before = app.accounts[0].masked.list().to_vec(); // when the read was sent
    let read = app.accounts[0].masked_reads.reading();

    let _ = app.handle_masked_email(MaskedMsg::Changed {
        account_id: "a".into(),
        id: "shop".into(),
        state: MaskedState::Enabled,
        result: Ok(()),
        failure: None,
    });
    let _ = app.handle_masked_email(MaskedMsg::Created {
        account_id: "a".into(),
        result: Ok(masked("made", "x.example", "")),
        failure: None,
    });
    let _ = app.handle_masked_email(MaskedMsg::Fetched(
        "a".into(),
        read,
        Ok(MaskedEmails::Known(before)),
    ));

    assert_eq!(
        address(&app, "shop").state,
        MaskedState::Enabled,
        "the enable was undone"
    );
    let list = app.accounts[0].masked.list();
    assert!(
        list.iter().any(|m| m.id == "made"),
        "the new address is gone"
    );
}

#[test]
fn a_read_sent_after_the_last_change_replaces_the_list() {
    let mut app = model();
    edited(
        &mut app,
        "shop",
        Purpose::typed("shop.example", "New").map_err(|e| e.to_string()),
    );
    let read = app.accounts[0].masked_reads.reading();
    let _ = app.handle_masked_email(MaskedMsg::Fetched(
        "a".into(),
        read,
        Ok(MaskedEmails::Known(vec![masked(
            "only",
            "only.example",
            "",
        )])),
    ));
    let ids: Vec<_> = app.accounts[0]
        .masked
        .list()
        .iter()
        .map(|m| m.id.as_str())
        .collect();
    assert_eq!(ids, ["only"]);
}
