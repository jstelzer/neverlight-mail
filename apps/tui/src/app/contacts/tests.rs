use super::*;

fn contact(name: &str, email: &str) -> Contact {
    Contact {
        name: name.into(),
        email: email.into(),
    }
}

#[test]
fn suggestions_show_only_under_the_field_typed_in() {
    let s = Suggestions {
        field: ComposeField::Cc,
        asked: 1,
        shown: vec![contact("Ada", "ada@example.com")],
        selected: 0,
    };
    assert_eq!(s.under(ComposeField::Cc).len(), 1);
    assert!(s.under(ComposeField::To).is_empty());
}

#[test]
fn the_book_shows_what_matches_its_search() {
    let ada = contact("Ada Lovelace", "ada@example.com");
    let grace = contact("Grace Hopper", "grace@navy.example");
    let mut panel = ContactsPanel {
        account_idx: 0,
        filter: String::new(),
        book: Book::Loading,
        selected: 0,
    };
    assert_eq!(panel.shown(), None);
    panel.book = Book::Loaded(vec![ada.clone(), grace.clone()]);
    assert_eq!(panel.shown(), Some(vec![&ada, &grace]));
    panel.filter = "hop".into();
    assert_eq!(panel.shown(), Some(vec![&grace]));
}
