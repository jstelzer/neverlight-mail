use serde_json::{Value, json};

use super::*;

/// Each message's exact JSON: the wire format PROTOCOL.md documents, which
/// the helpers in other languages implement.
fn wire<T: Serialize>(message: &T) -> Value {
    serde_json::to_value(message).expect("serialize")
}

fn read<T: for<'de> Deserialize<'de>>(value: Value) -> T {
    serde_json::from_value(value).expect("deserialize")
}

#[test]
fn a_show_in_each_mode() {
    let show = |mode| {
        ToHelper::Show(Show {
            html: "<p>Hi</p><img src=\"cid:logo@x\">".into(),
            parts: vec![Part {
                content_id: "logo@x".into(),
                mime_type: "image/png".into(),
                data: vec![0x89, b'P', b'N', b'G'],
            }],
            remote: RemoteContent::Blocked,
            mode,
        })
    };
    let parts = json!([{ "content_id": "logo@x", "mime_type": "image/png", "data": "iVBORw==" }]);
    assert_eq!(
        wire(&show(Mode::Window {
            title: "Sale".into()
        })),
        json!({
            "type": "show", "html": "<p>Hi</p><img src=\"cid:logo@x\">", "parts": parts,
            "remote": "blocked", "mode": { "kind": "window", "title": "Sale" },
        })
    );
    let snapshot = show(Mode::Snapshot {
        width: 800,
        scale: 2.0,
    });
    assert_eq!(
        wire(&snapshot)["mode"],
        json!({ "kind": "snapshot", "width": 800, "scale": 2.0 })
    );
    assert_eq!(read::<ToHelper>(wire(&snapshot)), snapshot);
}

#[test]
fn the_other_requests() {
    assert_eq!(
        wire(&ToHelper::Remote {
            remote: RemoteContent::Allowed
        }),
        json!({ "type": "remote", "remote": "allowed" })
    );
    assert_eq!(
        wire(&ToHelper::Resize { width: 640 }),
        json!({ "type": "resize", "width": 640 })
    );
    assert_eq!(wire(&ToHelper::Close), json!({ "type": "close" }));
}

#[test]
fn what_the_helper_sends() {
    assert_eq!(
        read::<FromHelper>(
            json!({ "type": "hello", "protocol": 1, "modes": ["window", "snapshot"] })
        ),
        FromHelper::Hello {
            protocol: 1,
            modes: vec![ModeName::Window, ModeName::Snapshot]
        }
    );
    assert_eq!(
        read::<FromHelper>(
            json!({ "type": "snapshot", "png": "iVBORw==", "width": 1600, "height": 9000 })
        ),
        FromHelper::Snapshot {
            png: vec![0x89, b'P', b'N', b'G'],
            width: 1600,
            height: 9000
        }
    );
    assert_eq!(
        read::<FromHelper>(json!({ "type": "link", "url": "https://shop.example/sale" })),
        FromHelper::Link {
            url: "https://shop.example/sale".into()
        }
    );
    assert_eq!(
        read::<FromHelper>(json!({ "type": "closed" })),
        FromHelper::Closed
    );
    assert_eq!(
        read::<FromHelper>(json!({ "type": "error", "message": "no display" })),
        FromHelper::Error {
            message: "no display".into()
        }
    );
}

#[test]
fn base64_with_escaped_slashes_reads() {
    // Swift's JSONEncoder writes `/` as `\/`.
    let line = r#"{"type":"snapshot","png":"\/\/8=","width":1,"height":1}"#;
    let got: FromHelper = serde_json::from_str(line).expect("parse");
    assert_eq!(
        got,
        FromHelper::Snapshot {
            png: vec![0xff, 0xff],
            width: 1,
            height: 1
        }
    );
}

#[test]
fn unknown_messages_and_bad_base64_are_refused() {
    assert!(serde_json::from_value::<FromHelper>(json!({ "type": "launch_missiles" })).is_err());
    assert!(
        serde_json::from_value::<FromHelper>(
            json!({ "type": "snapshot", "png": "@@", "width": 1, "height": 1 })
        )
        .is_err()
    );
}
