use tokio::io::{AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf, duplex, split};

use super::*;
use crate::protocol::{Mode, RemoteContent, Show};

type Client = Connection<BufReader<ReadHalf<DuplexStream>>, WriteHalf<DuplexStream>>;

/// A client wired to a fake helper's end; `said` is written before the
/// client opens.
async fn pair(said: &str) -> (Result<Client, HelperError>, DuplexStream) {
    let (client_end, mut helper_end) = duplex(1 << 20);
    helper_end.write_all(said.as_bytes()).await.expect("write");
    let (reader, writer) = split(client_end);
    (
        Connection::open(BufReader::new(reader), writer).await,
        helper_end,
    )
}

const HELLO: &str = "{\"type\":\"hello\",\"protocol\":1,\"modes\":[\"snapshot\"]}\n";

fn show(mode: Mode) -> ToHelper {
    ToHelper::Show(Show {
        html: "<p>Hi</p>".into(),
        parts: vec![],
        remote: RemoteContent::Blocked,
        mode,
    })
}

#[tokio::test]
async fn hello_gives_the_modes_and_messages_flow_both_ways() {
    let (client, helper) = pair(HELLO).await;
    let mut client = client.expect("open");
    assert_eq!(client.modes(), [ModeName::Snapshot]);

    client
        .send(&show(Mode::Snapshot {
            width: 800,
            scale: 1.0,
        }))
        .await
        .expect("send");
    let mut helper = BufReader::new(helper);
    let mut line = String::new();
    helper.read_line(&mut line).await.expect("read");
    assert!(
        line.starts_with("{\"type\":\"show\"") && line.ends_with('\n'),
        "{line}"
    );

    helper
        .get_mut()
        .write_all(b"\n{\"type\":\"link\",\"url\":\"https://x.example/\"}\n{\"type\":\"closed\"}\n")
        .await
        .expect("write");
    drop(helper);
    assert_eq!(
        client.recv().await.expect("link"),
        Some(FromHelper::Link {
            url: "https://x.example/".into()
        })
    );
    assert_eq!(
        client.recv().await.expect("closed"),
        Some(FromHelper::Closed)
    );
    assert_eq!(client.recv().await.expect("end"), None);
}

#[tokio::test]
async fn a_mode_the_helper_didnt_offer_isnt_sent() {
    let (client, _helper) = pair(HELLO).await;
    let mut client = client.expect("open");
    let refused = client.send(&show(Mode::Window { title: "x".into() })).await;
    assert!(
        matches!(refused, Err(HelperError::NotOffered(ModeName::Window))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn another_version_or_no_hello_is_refused() {
    let (other, _h) = pair("{\"type\":\"hello\",\"protocol\":2,\"modes\":[]}\n").await;
    assert!(matches!(other, Err(HelperError::Version(2))), "{other:?}");

    let (no_hello, _h) = pair("{\"type\":\"closed\"}\n").await;
    assert!(
        matches!(no_hello, Err(HelperError::NoHello(FromHelper::Closed))),
        "{no_hello:?}"
    );
}

#[tokio::test]
async fn a_helper_that_exits_before_hello_has_ended() {
    let (client_end, helper_end) = duplex(64);
    drop(helper_end);
    let (reader, writer) = split(client_end);
    let opened = Connection::open(BufReader::new(reader), writer).await;
    assert!(matches!(opened, Err(HelperError::Ended)), "{opened:?}");
}

#[tokio::test]
async fn a_line_that_isnt_a_message_is_malformed() {
    let (client, _h) = pair(&format!("{HELLO}not json\n")).await;
    let got = client.expect("open").recv().await;
    assert!(matches!(got, Err(HelperError::Malformed(_))), "{got:?}");
}

#[tokio::test]
async fn a_line_over_the_limit_is_refused() {
    let (client, _h) = pair(&format!(
        "{HELLO}{{\"type\":\"error\",\"message\":\"{}\"}}\n",
        "x".repeat(100)
    ))
    .await;
    let mut client = client.expect("open").with_max_line(64);
    let got = client.recv().await;
    assert!(matches!(got, Err(HelperError::TooLong)), "{got:?}");
}
