use super::*;

const MB: u64 = 1024 * 1024;

fn server(per_file: Option<u64>, per_email: Option<u64>) -> AttachmentLimits {
    AttachmentLimits {
        per_file,
        per_email,
    }
}

#[test]
fn a_file_over_the_upload_limit_is_refused_by_name() {
    let refusal = server(Some(10 * MB), None)
        .check(0, "big.mov", 12 * MB)
        .unwrap_err();
    assert_eq!(
        refusal.to_string(),
        "big.mov is 12 MB; this server takes files up to 10 MB"
    );
}

#[test]
fn the_server_total_applies_when_it_is_below_ours() {
    let limits = server(None, Some(10 * MB));
    assert_eq!(limits.check(6 * MB, "a", 4 * MB), Ok(()));
    assert_eq!(
        limits.check(6 * MB, "b", 5 * MB),
        Err(AttachmentRefusal::OverServerTotal {
            total: 11 * MB,
            limit: 10 * MB
        })
    );
}

#[test]
fn our_cap_applies_when_the_server_allows_more_or_doesnt_say() {
    let local = MAX_ATTACHMENT_BYTES as u64;
    for limits in [server(None, Some(100 * MB)), AttachmentLimits::LOCAL] {
        assert_eq!(limits.check(0, "a", local), Ok(()));
        assert_eq!(
            limits.check(local, "b", 1),
            Err(AttachmentRefusal::OverLocalTotal {
                total: local + 1,
                limit: local
            })
        );
    }
}

#[test]
fn check_all_adds_the_files_up_in_order() {
    let file = |name: &str, size: u64| AttachmentData {
        filename: name.into(),
        mime_type: "application/octet-stream".into(),
        data: vec![0; size as usize],
    };
    let limits = server(Some(3000), Some(5000));
    assert_eq!(
        limits.check_all(&[file("a", 2000), file("b", 2000)]),
        Ok(())
    );
    assert_eq!(
        limits.check_all(&[file("a", 2000), file("b", 2000), file("c", 2000)]),
        Err(AttachmentRefusal::OverServerTotal {
            total: 6000,
            limit: 5000
        })
    );
    assert!(matches!(
        limits.check_all(&[file("a", 4000)]),
        Err(AttachmentRefusal::FileTooLarge { .. })
    ));
}

#[test]
fn sizes_read_as_megabytes() {
    assert_eq!(mb(25 * MB), "25 MB");
    assert_eq!(mb(4 * MB + MB / 2), "4.5 MB");
    assert_eq!(mb(1), "0.1 MB");
}

#[test]
fn limits_come_from_the_session() {
    let session = crate::engine::session::JmapSession {
        max_size_upload: Some(50 * MB),
        max_size_attachments_per_email: Some(20 * MB),
        ..crate::engine::session::JmapSession::for_test("http://x")
    };
    assert_eq!(
        AttachmentLimits::from_session(&session),
        server(Some(50 * MB), Some(20 * MB))
    );
}
