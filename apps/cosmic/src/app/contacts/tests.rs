use super::*;

fn ada() -> Contact {
    Contact {
        name: "Ada Lovelace".into(),
        email: "ada@example.com".into(),
    }
}

#[test]
fn suggestions_show_only_under_the_field_typed_in() {
    let s = Suggestions {
        field: RecipientField::Cc,
        asked: 1,
        shown: vec![ada()],
    };
    assert_eq!(s.under(RecipientField::Cc), [ada()]);
    assert!(s.under(RecipientField::To).is_empty());
}

#[test]
fn each_field_has_its_own_input() {
    assert_ne!(RecipientField::To.input_id(), RecipientField::Cc.input_id());
}

#[test]
fn the_book_shows_what_matches_its_search() {
    let grace = Contact {
        name: "Grace Hopper".into(),
        email: "grace@navy.example".into(),
    };
    let mut dialog = BookDialog {
        account_id: "a".into(),
        filter: String::new(),
        book: book::Book::Loading,
    };
    assert_eq!(dialog.shown(), None);
    dialog.book = book::Book::Loaded(vec![ada(), grace.clone()]);
    assert_eq!(dialog.shown(), Some(vec![&ada(), &grace]));
    dialog.filter = "hop".into();
    assert_eq!(dialog.shown(), Some(vec![&grace]));
    dialog.filter = "nobody".into();
    assert_eq!(dialog.shown(), Some(vec![]));
}
