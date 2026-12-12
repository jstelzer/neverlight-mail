//! The account's push stream for Swift (#17): core's `push::watch` in a
//! task, its changes and its stop delivered through `wait_for_changes`.

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::push::{self, EventSourceConfig, PushStop};
use tokio::sync::mpsc;

use super::ffi::FfiError;

/// What the watch task sends.
pub(crate) enum PushEvent {
    /// The changed types, comma-joined.
    Changed(String),
    /// `watch` returned: reconnect, or poll.
    Stopped(PushStop),
}

/// Start watching. The task ends when `watch` stops or the receiver (the
/// session) is dropped.
pub(crate) fn spawn_watch(client: JmapClient) -> mpsc::Receiver<PushEvent> {
    let (tx, rx) = mpsc::channel::<PushEvent>(16);
    let changes = tx.clone();
    let stopped = tx.clone();
    let watching = tokio::spawn(async move {
        let stop = push::watch(&client, &EventSourceConfig::default(), move |change| {
            let types: Vec<String> = change.changed.keys().cloned().collect();
            let _ = changes.try_send(PushEvent::Changed(types.join(",")));
        })
        .await;
        let _ = stopped.send(PushEvent::Stopped(stop)).await;
    });
    // The session dropped the receiver: stop listening.
    tokio::spawn(async move {
        tx.closed().await;
        watching.abort();
    });
    rx
}

/// What Swift gets when the watch stops: Reconnect for a refused stream,
/// Failed (so it polls) for no push.
pub(crate) fn stop_error(stop: PushStop) -> FfiError {
    let message = stop.error().to_string();
    match stop {
        PushStop::Reconnect(_) => FfiError::Reconnect { message },
        PushStop::Poll(_) => FfiError::Failed { message },
    }
}
