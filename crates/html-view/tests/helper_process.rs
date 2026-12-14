//! A real child process: a shell script standing in for a helper.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use neverlight_mail_html_view::protocol::{
    FromHelper, Mode, ModeName, RemoteContent, Show, ToHelper,
};
use neverlight_mail_html_view::{HELPER, Helper, HelperError, locate_in};

/// Writes `nl-html-view` into `dir`: says hello, complains on stderr, then
/// answers each request with a link until it reads `close`.
fn fake_helper(dir: &Path, hello: &str) -> PathBuf {
    let path = dir.join(HELPER);
    let script = format!(
        r#"#!/bin/sh
echo '{hello}'
echo 'no display here' >&2
while IFS= read -r line; do
  case "$line" in
    *'"type":"close"'*) exit 0 ;;
    *) echo '{{"type":"link","url":"https://x.example/"}}' ;;
  esac
done
"#
    );
    std::fs::write(&path, script).expect("write");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    path
}

/// Starts the helper at `path`, again while Linux says the script is busy:
/// another test's spawn, forked while `fake_helper` had the file open for
/// writing, holds that open until it execs, and an executable open for
/// writing can't be run ("Text file busy"). Only a test writes a helper.
async fn start(path: &Path) -> Result<Helper, HelperError> {
    for _ in 0..50 {
        match Helper::start(path).await {
            Err(HelperError::Io(e)) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            started => return started,
        }
    }
    Helper::start(path).await
}

const HELLO: &str = r#"{"type":"hello","protocol":1,"modes":["snapshot"]}"#;

#[tokio::test]
async fn a_helper_is_started_talked_to_and_closed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut helper = start(&fake_helper(dir.path(), HELLO)).await.expect("start");
    assert_eq!(helper.modes(), [ModeName::Snapshot]);

    let show = ToHelper::Show(Show {
        html: "<p>Hi</p>".into(),
        parts: vec![],
        remote: RemoteContent::Blocked,
        mode: Mode::Snapshot {
            width: 640,
            scale: 1.0,
        },
    });
    helper.send(&show).await.expect("send");
    assert_eq!(
        helper.recv().await.expect("recv"),
        Some(FromHelper::Link {
            url: "https://x.example/".into()
        })
    );
    helper.close().await.expect("close");
}

#[tokio::test]
async fn a_helper_in_another_protocol_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let other = r#"{"type":"hello","protocol":9,"modes":[]}"#;
    let started = start(&fake_helper(dir.path(), other)).await;
    assert!(
        matches!(started, Err(HelperError::Version(9))),
        "{started:?}"
    );
}

#[tokio::test]
async fn a_missing_program_fails_to_start() {
    let started = Helper::start(Path::new("/nonexistent/nl-html-view")).await;
    assert!(matches!(started, Err(HelperError::Io(_))), "{started:?}");
}

#[test]
fn the_first_executable_helper_on_the_search_path_is_found() {
    let empty = tempfile::tempdir().expect("tempdir");
    let not_executable = tempfile::tempdir().expect("tempdir");
    std::fs::write(not_executable.path().join(HELPER), "").expect("write");
    let installed = tempfile::tempdir().expect("tempdir");
    let helper = fake_helper(installed.path(), HELLO);

    let dirs = [empty.path(), not_executable.path(), installed.path()].map(Path::to_path_buf);
    assert_eq!(locate_in(&dirs), Some(helper));
    assert_eq!(locate_in(&dirs[..2]), None);
}

#[tokio::test]
async fn a_split_helper_sends_from_one_half_and_reads_from_the_other() {
    let dir = tempfile::tempdir().expect("tempdir");
    let helper = start(&fake_helper(dir.path(), HELLO)).await.expect("start");
    let (mut requests, mut events) = helper.split();
    assert!(requests.offers(ModeName::Snapshot));
    let reader = tokio::spawn(async move { events.recv().await });
    requests
        .send(&ToHelper::Resize { width: 300 })
        .await
        .expect("send");
    let got = reader.await.expect("join").expect("recv");
    assert_eq!(
        got,
        Some(FromHelper::Link {
            url: "https://x.example/".into()
        })
    );
    requests.close().await.expect("close");
}
