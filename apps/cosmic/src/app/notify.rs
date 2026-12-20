//! Desktop notices of new mail (#329): off until turned on in Settings,
//! told by core's `NewMailWatch` when a folder sync lands. They go straight
//! to the desktop's notification service (`org.freedesktop.Notifications`),
//! not the portal, which depends on the backend the desktop installs.

use cosmic::app::Task;
use neverlight_mail_core::models::Folder;
use neverlight_mail_core::policy::Notify;

use super::{AppModel, Message};

impl AppModel {
    /// Account `idx`'s folders are about to be replaced by `after`: say so
    /// if that brings new mail.
    pub(super) fn announce_new_mail(&mut self, idx: usize, after: &[Folder]) -> Task<Message> {
        let Some((account, text)) = self.new_mail_notice(idx, after) else {
            return Task::none();
        };
        cosmic::task::future(async move { Message::NoticeSent(send(&account, &text).await) })
    }

    /// The notice's title (the account) and text, if there's one to show.
    fn new_mail_notice(&mut self, idx: usize, after: &[Folder]) -> Option<(String, String)> {
        let acct = &mut self.accounts[idx];
        // Also while notices are off, so the client's own changes don't
        // pile up until they're turned on.
        let new = acct.new_mail.synced(&acct.folders, after)?;
        match self.prefs.notify {
            Notify::Off => None,
            Notify::On => Some((acct.config.label.clone(), new.describe())),
        }
    }

    pub(super) fn notice_sent(&mut self, result: Result<(), String>) {
        if let Err(e) = result {
            log::error!("New-mail notice failed: {e}");
            self.status_message = format!("New mail, but the desktop notice failed: {e}");
        }
    }
}

#[cfg(target_os = "linux")]
async fn send(title: &str, text: &str) -> Result<(), String> {
    use ashpd::zbus::{Connection, zvariant::Value};
    use std::collections::HashMap;

    const SERVICE: &str = "org.freedesktop.Notifications";
    let hints = HashMap::from([
        ("desktop-entry", Value::from(super::APP_ID)),
        ("category", Value::from("email.arrived")),
    ]);
    let actions: Vec<&str> = Vec::new();
    // Name, replaces (none), icon, title, text, actions, hints, and how
    // long it stays (the desktop's choice).
    let notice = (
        "Neverlight Mail",
        0u32,
        super::APP_ID,
        title,
        text,
        actions,
        hints,
        -1i32,
    );
    let bus = Connection::session().await.map_err(|e| e.to_string())?;
    bus.call_method(
        Some(SERVICE),
        "/org/freedesktop/Notifications",
        Some(SERVICE),
        "Notify",
        &notice,
    )
    .await
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// COSMIC runs on Linux; elsewhere it's only built to check it.
#[cfg(not(target_os = "linux"))]
async fn send(_title: &str, _text: &str) -> Result<(), String> {
    Err("only Linux desktops have them".into())
}

#[cfg(test)]
#[path = "notify_tests.rs"]
mod tests;
