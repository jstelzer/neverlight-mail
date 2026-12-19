//! An `App` for tests: an in-memory cache, accounts that never connect,
//! nothing started.

use neverlight_mail_core::config::{
    AccountCapabilities, AuthMethod, ClientPrefs, HistorySync, ViewConfig,
};
use neverlight_mail_core::email::{SearchHit, SearchPage, Snippet, SnippetPart};
use neverlight_mail_core::search::{Results, SearchOrder};

use super::*;
use crate::app::search::{SearchMode, SearchState};

/// Accounts `(id, folders)`, the first active with its first folder
/// selected.
pub(crate) fn app(accounts: Vec<(&str, Vec<Folder>)>) -> App {
    let cache = CacheHandle::open_in_memory().expect("in-memory cache");
    let accounts = accounts
        .into_iter()
        .map(|(id, folders)| {
            let config = AccountConfig {
                id: id.to_string(),
                label: id.to_string(),
                jmap_url: String::new(),
                username: id.to_string(),
                auth: AuthMethod::AppPassword {
                    token: String::new(),
                },
                email_addresses: Vec::new(),
                capabilities: AccountCapabilities::default(),
                history_sync: HistorySync::Off,
            };
            AccountState {
                folders,
                ..AccountState::new(config, None)
            }
        })
        .collect();
    App::new(
        cache,
        accounts,
        ViewConfig::default(),
        ClientPrefs::default(),
    )
}

pub(crate) fn folder(mailbox_id: &str, name: &str, role: Option<&str>) -> Folder {
    Folder {
        name: name.into(),
        path: name.into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: mailbox_id.into(),
        role: role.map(str::to_string),
        sort_order: 0,
        parent_id: None,
        rights: Default::default(),
    }
}

/// Email `id` of `account`, alone in thread `thread`, in `mailbox`.
pub(crate) fn email(
    account: &str,
    id: &str,
    thread: &str,
    mailbox: &str,
    at: i64,
) -> MessageSummary {
    MessageSummary {
        account_id: account.into(),
        email_id: id.into(),
        subject: format!("subject {id}"),
        from: "bob@example.com".into(),
        to: String::new(),
        cc: String::new(),
        date: String::new(),
        is_read: true,
        is_starred: false,
        has_attachments: false,
        thread_id: Some(thread.into()),
        mailbox_ids: vec![mailbox.into()],
        timestamp: at,
        message_id: String::new(),
        in_reply_to: None,
        reply_to: None,
    }
}

/// A search browsing what `account`'s server found: `emails`, each with a
/// snippet whose subject is its own id.
pub(crate) fn show_server_hits(app: &mut App, account: &str, emails: Vec<MessageSummary>) {
    let mut results = Results::new(SearchOrder::Newest, Vec::new());
    results.asking(account);
    let hits = emails
        .into_iter()
        .map(|email| SearchHit {
            snippet: Some(Snippet {
                subject: Some(vec![SnippetPart::Match(email.email_id.clone())]),
                preview: None,
            }),
            email,
        })
        .collect();
    results.server_page(
        account,
        SearchPage {
            hits,
            total: None,
            next: None,
        },
    );
    app.search = Some(SearchState {
        query: "subject".into(),
        mode: SearchMode::Browsing,
        order: SearchOrder::Newest,
        results: Some(results),
        suggestion: None,
        asked: vec![account.to_string()],
    });
    app.show_search_rows();
}

/// The selected thread taken out of the list, as a move does first.
pub(crate) fn move_selected_away(app: &mut App) -> ThreadSummary {
    app.remove_selected().thread
}
