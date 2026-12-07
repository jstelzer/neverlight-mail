//! History sync subscription for accounts that opt in (`history_sync`).

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use neverlight_mail_core::backfill;
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::config::AccountId;
use neverlight_mail_core::store::CacheHandle;

use super::Message;

/// Runs one history sync over `mailboxes` and ends. It emits nothing: synced
/// threads reach the list through paging. The subscription is keyed by
/// account, so it runs again only after it leaves and rejoins the set
/// (a reconnect, or folders reloaded from empty).
pub(super) fn history_sync_stream(
    client: JmapClient,
    cache: CacheHandle,
    account_id: AccountId,
    mailboxes: Vec<String>,
    max_per_mailbox: Option<u32>,
    pause: Arc<AtomicBool>,
) -> impl futures::Stream<Item = Message> {
    cosmic::iced::stream::channel(1, async move |_output| {
        backfill::sync_history(
            &client,
            &cache,
            &account_id,
            &mailboxes,
            max_per_mailbox,
            &pause,
        )
        .await;
    })
}
