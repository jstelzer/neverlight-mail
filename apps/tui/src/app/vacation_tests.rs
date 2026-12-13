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
fn the_editors_lines_are_the_text() {
    let mut form = Form::new(away());
    form.text = TextArea::new(vec!["One".into(), String::new(), "Two".into()]);
    assert_eq!(form.response().expect("response").text, "One\n\nTwo");
}

#[test]
fn a_bad_day_is_named() {
    let mut form = Form::new(away());
    form.fields.back = "Friday".into();
    let why = form.response().unwrap_err();
    assert!(why.contains("Friday"), "{why}");
}

#[test]
fn tab_visits_every_field_and_back_tab_undoes_it() {
    let mut seen = vec![Field::Reply];
    let mut field = next(Field::Reply);
    while field != Field::Reply {
        seen.push(field);
        field = next(field);
    }
    assert_eq!(seen.len(), 5);
    for f in seen {
        assert_eq!(previous(next(f)), f);
    }
}
