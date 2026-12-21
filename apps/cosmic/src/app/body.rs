use cosmic::app::Task;
use cosmic::widget::{image, markdown, text_editor};
use futures::future::AbortHandle;
use futures::stream::Abortable;

use super::settings::mark_read_wait;
use super::{AppModel, BodyError, ConversationEntry, ConversationSource, Message};
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::{AttachmentData, MessageSummary};
use neverlight_mail_core::policy::Doing;
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::threads;

const MAX_MD_ITEMS: usize = 200;

fn parse_markdown_capped(markdown_body: &str, plain_body: &str) -> Vec<markdown::Item> {
    let items: Vec<markdown::Item> = markdown::parse(markdown_body).collect();
    if items.len() <= MAX_MD_ITEMS {
        items
    } else {
        log::warn!(
            "Markdown items ({}) exceed cap ({}), falling back to plain text",
            items.len(),
            MAX_MD_ITEMS
        );
        markdown::parse(plain_body).collect()
    }
}

fn build_image_handles(attachments: &[AttachmentData]) -> Vec<Option<image::Handle>> {
    attachments
        .iter()
        .map(|a| {
            if a.is_image() {
                Some(image::Handle::from_bytes(a.data.clone()))
            } else {
                None
            }
        })
        .collect()
}

/// Load one conversation email's body: cache first, then the server (saved
/// to the cache).
fn body_fetch_task(
    cache: CacheHandle,
    client: Option<JmapClient>,
    account_id: String,
    email_id: String,
    epoch: u64,
    thread_id: String,
) -> Task<Message> {
    cosmic::task::future(async move {
        let result = async {
            if let Ok(Some(body)) = cache.load_body(account_id.clone(), email_id.clone()).await {
                return Ok(body);
            }
            let Some(client) = client else {
                return Err(BodyError::Offline);
            };
            let (md_body, plain_body, attachments) =
                neverlight_mail_core::email::get_body(&client, &email_id)
                    .await
                    .map_err(|e| BodyError::Failed(Failure::from(e)))?;
            if let Err(e) = cache
                .save_body(
                    account_id.clone(),
                    email_id.clone(),
                    md_body.clone(),
                    plain_body.clone(),
                    attachments.clone(),
                )
                .await
            {
                log::warn!("Failed to cache body: {}", e);
            }
            Ok((md_body, plain_body, attachments))
        }
        .await;
        Message::ConversationBodyLoaded {
            account_id,
            thread_id,
            email_id,
            epoch,
            result,
        }
    })
}

impl AppModel {
    /// Check if a from address matches any of the account's email addresses.
    fn is_sent_message(&self, from: &str, account_id: &str) -> bool {
        let from_lower = from.to_lowercase();
        self.account_index(account_id)
            .and_then(|idx| self.accounts.get(idx))
            .is_some_and(|acct| {
                acct.config
                    .email_addresses
                    .iter()
                    .any(|addr| from_lower.contains(&addr.to_lowercase()))
            })
    }

    pub(super) fn clear_conversation(&mut self) {
        self.conversation.clear();
        self.conversation_editors.clear();
        self.active_conversation_id = None;
        self.prune_inline();
    }

    /// Show a conversation's emails, keeping bodies already loaded for the
    /// same emails, and fetch the rest.
    fn apply_conversation(
        &mut self,
        thread_id: String,
        epoch: u64,
        messages: Vec<MessageSummary>,
    ) -> Task<Message> {
        let mut previous: Vec<(ConversationEntry, text_editor::Content)> = self
            .conversation
            .drain(..)
            .zip(self.conversation_editors.drain(..))
            .collect();
        let mut to_fetch: Vec<(String, String)> = Vec::new();
        for m in &messages {
            let kept = previous
                .iter()
                .position(|(e, _)| e.email_id == m.email_id && e.loaded)
                .map(|i| previous.swap_remove(i));
            let (mut entry, editor) = kept.unwrap_or_else(|| {
                to_fetch.push((m.account_id.clone(), m.email_id.clone()));
                (
                    ConversationEntry {
                        email_id: m.email_id.clone(),
                        summary: m.clone(),
                        markdown_items: Vec::new(),
                        plain_body: String::new(),
                        attachments: Vec::new(),
                        image_handles: Vec::new(),
                        is_sent: self.is_sent_message(&m.from, &m.account_id),
                        loaded: false,
                    },
                    text_editor::Content::new(),
                )
            });
            entry.summary = m.clone();
            self.conversation.push(entry);
            self.conversation_editors.push(editor);
        }

        let active_still_listed = self
            .active_conversation_id
            .as_ref()
            .is_some_and(|id| self.conversation.iter().any(|e| &e.email_id == id));
        if !active_still_listed {
            self.active_conversation_id = self.conversation.last().map(|e| e.email_id.clone());
        }

        self.prune_inline();
        self.update_conversation_status();
        let Some(cache) = self.cache.clone() else {
            return Task::none();
        };
        let tasks: Vec<Task<Message>> = to_fetch
            .into_iter()
            .map(|(account_id, email_id)| {
                let client = self.client_for_account(&account_id);
                body_fetch_task(
                    cache.clone(),
                    client,
                    account_id,
                    email_id,
                    epoch,
                    thread_id.clone(),
                )
            })
            .collect();
        cosmic::task::batch(tasks)
    }

    fn update_conversation_status(&mut self) {
        let loaded = self.conversation.iter().filter(|e| e.loaded).count();
        let total = self.conversation.len();
        self.status_message = if loaded == total {
            "Ready".into()
        } else {
            format!("Loading conversation ({loaded}/{total})...")
        };
    }

    /// The selected row's thread ID.
    fn selected_thread_id(&self) -> Option<&str> {
        self.selected_thread
            .and_then(|i| self.threads.get(i))
            .map(|t| t.thread_id.as_str())
    }

    pub(super) fn handle_body(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::OpenThread(index) => {
                let Some(thread) = self.threads.get(index).cloned() else {
                    return Task::none();
                };
                self.selected_thread = Some(index);
                self.auto_read_suppressed = false;
                self.body_epoch = self.body_epoch.saturating_add(1);
                let epoch = self.body_epoch;
                if let Some(handle) = self.body_abort.take() {
                    handle.abort();
                }
                self.clear_conversation();

                let mut tasks: Vec<Task<Message>> = Vec::new();
                if let Some(wait) = mark_read_wait(self.prefs.mark_read, &thread) {
                    let thread_id = thread.thread_id.clone();
                    tasks.push(cosmic::task::future(async move {
                        tokio::time::sleep(wait).await;
                        Message::AutoMarkRead(thread_id)
                    }));
                }

                let Some(cache) = self.cache.clone() else {
                    self.status_message = "Cache unavailable".into();
                    return cosmic::task::batch(tasks);
                };
                let account_id = thread.account_id.clone();
                let thread_id = thread.thread_id.clone();
                let viewed = thread.mailbox_id.clone();
                let client = self.client_for_account(&account_id);
                self.status_message = "Loading conversation...".into();

                let (abort_handle, abort_reg) = AbortHandle::new_pair();
                self.body_abort = Some(abort_handle);
                let load = cosmic::iced::stream::channel(2, async move |mut output| {
                    use futures::SinkExt;
                    let cached =
                        threads::cached_conversation(&cache, &account_id, &thread_id, &viewed)
                            .await
                            .map_err(Failure::from);
                    let _ = output
                        .send(Message::ConversationLoaded {
                            account_id: account_id.clone(),
                            thread_id: thread_id.clone(),
                            epoch,
                            source: ConversationSource::Cache,
                            result: cached,
                        })
                        .await;
                    let Some(client) = client else {
                        return;
                    };
                    let fresh = threads::load_conversation(
                        &client,
                        &cache,
                        &account_id,
                        &thread_id,
                        &viewed,
                    )
                    .await
                    .map_err(Failure::from);
                    let _ = output
                        .send(Message::ConversationLoaded {
                            account_id,
                            thread_id,
                            epoch,
                            source: ConversationSource::Server,
                            result: fresh,
                        })
                        .await;
                });
                tasks.push(cosmic::task::stream(Abortable::new(load, abort_reg)));
                return cosmic::task::batch(tasks);
            }

            Message::ConversationLoaded {
                account_id,
                thread_id,
                epoch,
                source,
                result,
            } => {
                if self.body_epoch != epoch || self.selected_thread_id() != Some(&thread_id) {
                    self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
                    return Task::none();
                }
                let messages = match (source, result) {
                    (_, Ok(messages)) if !messages.is_empty() => messages,
                    (ConversationSource::Cache, Ok(_)) => return Task::none(),
                    (ConversationSource::Cache, Err(e)) => {
                        log::warn!("Cached conversation failed: {}", e);
                        return Task::none();
                    }
                    (ConversationSource::Server, Ok(_)) => {
                        self.status_message = "Conversation is empty".into();
                        return Task::none();
                    }
                    (ConversationSource::Server, Err(e)) => {
                        log::warn!("Conversation load failed: {}", e);
                        if self.conversation.is_empty() {
                            self.set_status_error(format!("Failed to load conversation: {e}"));
                        }
                        let Some(idx) = self.account_index(&account_id) else {
                            return Task::none();
                        };
                        return self.handle_failure(idx, &e, Doing::Sync);
                    }
                };
                return self.apply_conversation(thread_id, epoch, messages);
            }

            Message::ConversationBodyLoaded {
                account_id,
                thread_id,
                email_id,
                epoch,
                result,
            } => {
                // Stale check: epoch must match and current thread must match
                if self.body_epoch != epoch {
                    self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
                    return Task::none();
                }
                if self.selected_thread_id() != Some(&thread_id) {
                    self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
                    return Task::none();
                }

                let Some(entry_idx) = self
                    .conversation
                    .iter()
                    .position(|e| e.email_id == email_id)
                else {
                    return Task::none();
                };
                let entry = &mut self.conversation[entry_idx];

                match result {
                    Ok((markdown_body, plain_body, attachments)) => {
                        entry.markdown_items = parse_markdown_capped(&markdown_body, &plain_body);
                        entry.image_handles = build_image_handles(&attachments);
                        if let Some(editor) = self.conversation_editors.get_mut(entry_idx) {
                            *editor = text_editor::Content::with_text(&plain_body);
                        }
                        entry.plain_body = plain_body;
                        entry.attachments = attachments;
                        entry.loaded = true;
                        self.update_conversation_status();
                        return self.request_inline(&account_id, &email_id);
                    }
                    Err(e) => {
                        let msg = format!("Failed to load: {e}");
                        entry.markdown_items = markdown::parse(&msg).collect();
                        if let Some(editor) = self.conversation_editors.get_mut(entry_idx) {
                            *editor = text_editor::Content::with_text(&msg);
                        }
                        entry.loaded = true;
                        if let BodyError::Failed(failure) = e
                            && let Some(idx) = self.account_index(&account_id)
                        {
                            self.update_conversation_status();
                            return self.handle_failure(idx, &failure, Doing::Sync);
                        }
                    }
                }

                self.update_conversation_status();
            }

            Message::SetActiveConversation(ref email_id) => {
                self.active_conversation_id = Some(email_id.clone());
            }

            Message::SaveConversationAttachment {
                ref email_id,
                index,
            } => {
                let att = self
                    .conversation
                    .iter()
                    .find(|e| e.email_id == *email_id)
                    .and_then(|e| e.attachments.get(index));
                if let Some(att) = att.cloned() {
                    // Core cleans the sender's name and never replaces a file.
                    return cosmic::task::future(async move {
                        use neverlight_mail_core::attachment;
                        let saved = attachment::save(&attachment::downloads_dir(), &att).await;
                        Message::SaveAttachmentComplete(
                            saved.map(|path| path.display().to_string()),
                        )
                    });
                }
            }

            Message::LinkClicked(url) => {
                // The markdown links to the web and mail only; this is the
                // check at the click (#281). Mail opens compose (#330).
                self.follow_link(url.as_str());
            }

            Message::ToggleSelectableView => {
                self.preview_selectable = !self.preview_selectable;
            }

            Message::CopyBody => {
                // Copy the active entry's body
                let entry = self
                    .active_conversation_id
                    .as_ref()
                    .and_then(|id| self.conversation.iter().find(|e| &e.email_id == id));
                if let Some(entry) = entry.filter(|e| !e.plain_body.is_empty()) {
                    return cosmic::iced::clipboard::write(entry.plain_body.clone());
                }
            }

            Message::ConversationBodyAction { index, action } => {
                if !action.is_edit()
                    && let Some(editor) = self.conversation_editors.get_mut(index)
                {
                    editor.perform(action);
                }
            }

            Message::SaveAttachmentComplete(Ok(path)) => {
                self.status_message = format!("Saved to {path}");
            }
            Message::SaveAttachmentComplete(Err(e)) => {
                self.status_message = e;
                log::error!("Attachment save failed: {}", self.status_message);
            }

            _ => {}
        }
        Task::none()
    }
}
