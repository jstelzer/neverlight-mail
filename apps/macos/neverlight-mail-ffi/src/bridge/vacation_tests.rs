use super::*;
use crate::bridge::fixtures::ffi_fixture_vacation;

fn form(vacation: &FfiVacation) -> FfiVacationForm {
    vacation.vacation_form().expect("a form")
}

#[test]
fn an_untouched_form_is_what_was_read() {
    let read = ffi_fixture_vacation();
    let edited = read.vacation_edited(form(&read)).expect("edited");
    assert_eq!(edited.found, read.found);
}

#[test]
fn a_bad_day_is_named() {
    let read = ffi_fixture_vacation();
    let mut f = form(&read);
    f.back = "Friday".into();
    let Err(FfiError::Failed { message }) = read.vacation_edited(f) else {
        panic!("not refused");
    };
    assert!(message.contains("Friday"), "{message}");
}

#[test]
fn turning_it_off_ends_the_summary() {
    let read = ffi_fixture_vacation();
    assert_eq!(read.vacation_summary().as_deref(), Some("replying"));
    let mut f = form(&read);
    f.reply = FfiAutoReply::Off;
    let off = read.vacation_edited(f).expect("edited");
    assert_eq!(off.vacation_summary(), None);
    assert!(matches!(form(&off).reply, FfiAutoReply::Off));
}

#[test]
fn without_an_auto_reply_there_is_no_form() {
    let none = FfiVacation { found: None };
    assert!(none.vacation_form().is_none());
    assert_eq!(none.vacation_summary(), None);
    let f = form(&ffi_fixture_vacation());
    assert!(none.vacation_edited(f).is_err());
}
