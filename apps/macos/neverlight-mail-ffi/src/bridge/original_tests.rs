use super::*;
use crate::bridge::fixtures::{
    ffi_fixture_original, ffi_fixture_original_no_html, ffi_fixture_original_unshowable,
};

#[test]
fn html_crosses_with_its_parts() {
    let original = ffi_fixture_original();
    assert!(matches!(original.kind(), FfiOriginalKind::Html));
    assert!(original.html().contains("cid:logo@shop.example"));
    assert_eq!(original.unshowable_reason(), "");
    assert_eq!(original.part_count(), 2);
    assert_eq!(original.part_content_id(0), "logo@shop.example");
    assert_eq!(original.part_mime_type(0), "image/png");
    assert_eq!(original.part_data(0), vec![0x89, b'P', b'N', b'G']);
    assert_eq!(original.part_content_id(2), "");
    assert!(original.part_data(2).is_empty());
}

#[test]
fn the_other_kinds_have_no_html_and_no_parts() {
    let none = ffi_fixture_original_no_html();
    assert!(matches!(none.kind(), FfiOriginalKind::NoHtml));
    assert_eq!((none.html(), none.part_count()), (String::new(), 0));

    let unshowable = ffi_fixture_original_unshowable();
    assert!(matches!(unshowable.kind(), FfiOriginalKind::Unshowable));
    assert!(!unshowable.unshowable_reason().is_empty());
    assert_eq!(
        (unshowable.html(), unshowable.part_count()),
        (String::new(), 0)
    );
}
