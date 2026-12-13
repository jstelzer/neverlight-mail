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
