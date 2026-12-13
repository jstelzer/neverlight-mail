use super::*;

fn away() -> VacationResponse {
    VacationResponse {
        reply: AutoReply::On,
        from: None,
        until: None,
        subject: Some("Out".into()),
        text: "Away.\nBack soon.".into(),
    }
}

#[test]
fn an_untouched_form_saves_what_it_read() {
    assert_eq!(Form::new(away()).response(), Ok(away()));
}

#[test]
fn the_editors_text_is_the_reply() {
    let mut form = Form::new(away());
    form.text = text_editor::Content::with_text("One\n\nTwo\n");
    assert_eq!(form.response().expect("response").text, "One\n\nTwo");
}

#[test]
fn a_bad_day_is_named() {
    let mut form = Form::new(away());
    form.fields.from = "Monday".into();
    let why = form.response().unwrap_err();
    assert!(why.contains("Monday"), "{why}");
}

#[test]
fn only_a_known_auto_reply_that_is_on_has_a_summary() {
    assert_eq!(AutoReplyState::Unknown.summary(), None);
    assert_eq!(AutoReplyState::NotOffered.summary(), None);
    let off = VacationResponse {
        reply: AutoReply::Off,
        ..away()
    };
    assert_eq!(AutoReplyState::Known(off).summary(), None);
    assert_eq!(
        AutoReplyState::Known(away()).summary().as_deref(),
        Some("replying")
    );
}
