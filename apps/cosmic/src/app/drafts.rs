//! Drafts (#10): compose saves on this device a moment after each edit,
//! pushes to the Drafts mailbox now and then, and queues (outbox.rs, #11)
//! or discards through core. Closing compose keeps the draft; a Drafts-folder message opens for
//! editing.

use std::time::{Duration, Instant};

use cosmic::app::Task;
use cosmic::widget::text_editor;
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::drafts::{
    self, Discarded, Draft, DraftId, PushNotice, SavedDraft, outbox,
};
use neverlight_mail_core::mailbox::find_by_role;
use neverlight_mail_core::models::AttachmentData;
use neverlight_mail_core::store::CacheHandle;

use super::{AppModel, ComposePhase, Message};
use crate::ui::compose_dialog::ComposeMode;
use crate::ui::message_view::FolderKind;

/// How long after an edit compose saves.
const SAVE_DELAY: Duration = Duration::from_millis(1500);
/// The most often compose pushes to the server while typing.
const PUSH_INTERVAL: Duration = Duration::from_secs(30);

/// Whether the saved draft has compose's attachments. Saving them again
/// makes the next push upload them again, so it's only done on a change.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Attachments {
    #[default]
    Changed,
    Saved,
}

enum Push {
    /// Only when the last push is older than `PUSH_INTERVAL`.
    WhenDue,
    Now,
}

/// The draft compose saves to.
#[derive(Debug, Default)]
pub struct ComposeDraft {
    /// Made on the first edit: text a reply or forward fills in isn't one.
    id: Option<DraftId>,
    /// Counts edits; a delayed save runs only if no edit came after it.
    edits: u64,
    last_push: Option<Instant>,
    attachments: Attachments,
    /// Compose's Cc and Bcc (#350) fields. They live with the draft so the
    /// app model's field list doesn't grow.
    cc: String,
    bcc: String,
}

impl ComposeDraft {
    /// A new draft with its Cc and Bcc filled in: a reply's Cc, a mail
    /// link's (#330).
    pub(super) fn with_copies(cc: String, bcc: String) -> Self {
        ComposeDraft {
            cc,
            bcc,
            ..Default::default()
        }
    }

    pub(super) fn cc(&self) -> &str {
        &self.cc
    }

    pub(super) fn bcc(&self) -> &str {
        &self.bcc
    }
}

#[derive(Debug, Clone)]
pub enum DraftMsg {
    /// The save delay after edit number `.0` ran out.
    SaveDue(u64),
    /// The user changed the Cc field.
    CcChanged(String),
    BccChanged(String),
    /// Saved; pushed, if it was, with what the push found (#296).
    Saved(Result<Option<PushNotice>, String>),
    /// Open the selected Drafts-folder message in compose.
    Edit,
    Resumed(Result<Box<SavedDraft>, String>),
    Discard,
    /// `Ok(Some(why))`: discarded here, but the server copy stayed.
    Discarded(Result<Option<String>, String>),
    /// Saved and queued in this account's outbox.
    Queued(String, Result<(), String>),
    /// Work nobody waits on, for the log.
    Background(Result<String, String>),
}

impl AppModel {
    pub(super) fn handle_draft(&mut self, message: DraftMsg) -> Task<Message> {
        match message {
            DraftMsg::SaveDue(edit) => {
                let current = self.compose_draft.id.is_some() && edit == self.compose_draft.edits;
                if self.compose_phase == ComposePhase::Open && current {
                    return self.save_task(Push::WhenDue);
                }
            }
            DraftMsg::CcChanged(cc) => {
                self.compose_draft.cc = cc;
                let edited = self.draft_edited();
                return Task::batch([edited, self.suggest(crate::app::RecipientField::Cc)]);
            }
            DraftMsg::BccChanged(bcc) => {
                self.compose_draft.bcc = bcc;
                let edited = self.draft_edited();
                return Task::batch([edited, self.suggest(crate::app::RecipientField::Bcc)]);
            }
            DraftMsg::Saved(Ok(None)) => {}
            DraftMsg::Saved(Ok(Some(notice))) => self.status_message = notice.message().into(),
            DraftMsg::Saved(Err(e)) => {
                self.compose_draft.attachments = Attachments::Changed;
                log::error!("{e}");
                self.status_message = e;
            }
            DraftMsg::Edit => return self.edit_draft(),
            DraftMsg::Resumed(Ok(saved)) => self.open_resumed(*saved),
            DraftMsg::Resumed(Err(e)) => self.status_message = e,
            DraftMsg::Discard => return self.discard_compose(),
            DraftMsg::Discarded(result) => {
                self.status_message = match result {
                    Ok(None) => "Draft discarded".into(),
                    Ok(Some(why)) => {
                        format!("Draft discarded here; still in Drafts on the server: {why}")
                    }
                    Err(e) => format!("Couldn't discard the draft: {e}"),
                };
            }
            DraftMsg::Queued(account_id, Ok(())) => {
                self.compose_phase = ComposePhase::Closed;
                self.compose_draft = ComposeDraft::default();
                self.compose_to.clear();
                self.compose_subject.clear();
                self.compose_body = text_editor::Content::new();
                self.compose_in_reply_to = None;
                self.compose_references = None;
                self.compose_responds_to = None;
                self.compose_attachments.clear();
                self.compose_error = None;
                let connected = self
                    .account_index(&account_id)
                    .is_some_and(|i| self.accounts[i].client.is_some());
                self.status_message = if connected {
                    "Sending…".into()
                } else {
                    "In the Outbox: it goes when the account connects".into()
                };
                return Task::batch([
                    self.list_outbox(&account_id),
                    self.drain_outbox(&account_id),
                ]);
            }
            DraftMsg::Queued(_, Err(e)) => {
                // The draft stays saved; Send again, or Close to keep it.
                self.compose_phase = ComposePhase::Open;
                self.clear_suggestions();
                self.compose_error = Some(format!("Not sent: {e}"));
            }
            DraftMsg::Background(Ok(done)) => log::info!("{done}"),
            DraftMsg::Background(Err(e)) => log::warn!("{e}"),
        }
        Task::none()
    }

    /// The user changed compose: start the draft if needed, and save it a
    /// moment after the last edit.
    pub(super) fn draft_edited(&mut self) -> Task<Message> {
        let draft = &mut self.compose_draft;
        draft.id.get_or_insert_with(DraftId::new);
        draft.edits += 1;
        let edit = draft.edits;
        cosmic::task::future(async move {
            tokio::time::sleep(SAVE_DELAY).await;
            Message::Draft(DraftMsg::SaveDue(edit))
        })
    }

    pub(super) fn attachments_edited(&mut self) -> Task<Message> {
        self.compose_draft.attachments = Attachments::Changed;
        self.draft_edited()
    }

    /// Compose switched accounts. A draft stays with the account it was
    /// started in, so the old one is discarded and a new one started.
    pub(super) fn draft_account_changed(&mut self, old_account: usize) -> Task<Message> {
        let old = std::mem::take(&mut self.compose_draft);
        let Some(id) = old.id else {
            return Task::none();
        };
        let discard = self.discard_task(old_account, id, DraftMsg::Background);
        Task::batch([discard, self.attachments_edited()])
    }

    /// Compose closed: keep the draft, saved here and pushed to Drafts.
    pub(super) fn close_compose(&mut self) -> Task<Message> {
        self.compose_phase = ComposePhase::Closed;
        if self.compose_draft.id.is_none() {
            return Task::none();
        }
        let save = self.save_task(Push::Now);
        self.compose_draft = ComposeDraft::default();
        self.status_message = "Draft saved".into();
        save
    }

    /// Close compose and delete the draft here and on the server.
    fn discard_compose(&mut self) -> Task<Message> {
        self.compose_phase = ComposePhase::Closed;
        let Some(id) = std::mem::take(&mut self.compose_draft).id else {
            return Task::none();
        };
        self.discard_task(self.compose_account, id, |result| {
            DraftMsg::Discarded(result.map(|left| (!left.is_empty()).then_some(left)))
        })
    }

    /// Discard draft `id` of account `account`. `done` gets why the server
    /// copy stayed, or "" if it didn't.
    fn discard_task(
        &self,
        account: usize,
        id: DraftId,
        done: fn(Result<String, String>) -> DraftMsg,
    ) -> Task<Message> {
        let Some(cache) = self.cache.clone() else {
            return Task::none();
        };
        let client = self.accounts.get(account).and_then(|a| a.client.clone());
        cosmic::task::future(async move {
            let result = match client {
                Some(client) => match drafts::discard(&client, &cache, &id).await {
                    Ok(Discarded::Everywhere) => Ok(String::new()),
                    Ok(Discarded::ServerCopyLeft { failure, .. }) => Ok(failure.message),
                    Err(e) => Err(e.to_string()),
                },
                None => match cache.discard_draft(id).await {
                    Ok(None) => Ok(String::new()),
                    Ok(Some(_)) => Ok("not connected".into()),
                    Err(e) => Err(e.to_string()),
                },
            };
            Message::Draft(done(result))
        })
    }

    /// Send compose: save it as a draft and queue it in the outbox, which
    /// sends it now if connected, else when the account connects (#11).
    pub(super) fn send_compose(&mut self) -> Task<Message> {
        self.compose_draft.id.get_or_insert_with(DraftId::new);
        let Some(draft) = self.draft_snapshot() else {
            self.compose_error = Some("No account selected".into());
            return Task::none();
        };
        let Some(cache) = self.cache.clone() else {
            self.compose_error = Some("The mail cache isn't open".into());
            return Task::none();
        };
        let attachments = self.take_changed_attachments();
        self.compose_phase = ComposePhase::Sending;
        self.compose_error = None;
        let account_id = draft.account_id.clone();
        cosmic::task::future(async move {
            let id = draft.id.clone();
            let result = match save(&cache, draft, attachments, None).await {
                // Not pushed (no target): nothing to tell.
                Ok(_) => outbox::queue(&cache, &id).await.map_err(|e| e.to_string()),
                Err(e) => Err(e),
            };
            Message::Draft(DraftMsg::Queued(account_id, result))
        })
    }

    /// Open the selected Drafts-folder message in compose: this device's
    /// copy if it has one, else the server's.
    fn edit_draft(&mut self) -> Task<Message> {
        if self.compose_phase.is_open() {
            return Task::none();
        }
        let Some((msg, _, _)) = self.reply_target() else {
            return Task::none();
        };
        let client = self
            .account_index(&msg.account_id)
            .and_then(|i| self.accounts[i].client.clone());
        let (Some(cache), Some(client)) = (self.cache.clone(), client) else {
            self.status_message = "Not connected".into();
            return Task::none();
        };
        cosmic::task::future(async move {
            let result = drafts::resume(&client, &cache, &msg.account_id, &msg.email_id)
                .await
                .map(Box::new)
                .map_err(|e| format!("Couldn't open the draft: {e}"));
            Message::Draft(DraftMsg::Resumed(result))
        })
    }

    pub(super) fn open_resumed(&mut self, saved: SavedDraft) {
        let d = saved.draft;
        let Some(account) = self.account_index(&d.account_id) else {
            return;
        };
        self.compose_mode = ComposeMode::Draft;
        self.compose_account = account;
        self.refresh_compose_cache();
        self.compose_from = self
            .compose_cached_from
            .iter()
            .position(|a| *a == d.from)
            .unwrap_or(0);
        self.compose_to = d.to;
        self.compose_subject = d.subject;
        self.compose_body = text_editor::Content::with_text(&d.body);
        self.compose_in_reply_to = d.in_reply_to;
        self.compose_references = d.references;
        self.compose_responds_to = d.responds_to;
        self.compose_attachments = saved.attachments;
        self.compose_error = None;
        self.compose_draft = ComposeDraft {
            id: Some(d.id),
            edits: 0,
            last_push: Some(Instant::now()),
            attachments: Attachments::Saved,
            cc: d.cc,
            bcc: d.bcc,
        };
        self.compose_phase = ComposePhase::Open;
        self.clear_suggestions();
    }

    /// Push the account's drafts saved offline or before the app quit.
    pub(super) fn push_pending_drafts(&self, account_id: &str) -> Task<Message> {
        let Some(account) = self.account_index(account_id) else {
            return Task::none();
        };
        let (Some(cache), Some((client, mailbox))) =
            (self.cache.clone(), self.push_target(account))
        else {
            return Task::none();
        };
        let account_id = account_id.to_owned();
        cosmic::task::future(async move {
            let result = drafts::push_pending(&client, &cache, &account_id, &mailbox)
                .await
                .map(|n| format!("{account_id}: pushed {n} pending drafts"))
                .map_err(|e| format!("{account_id}: pushing pending drafts failed: {e}"));
            Message::Draft(DraftMsg::Background(result))
        })
    }

    /// Whether the open folder is a Drafts mailbox.
    pub(super) fn folder_kind(&self) -> FolderKind {
        let folder = self
            .active_account
            .zip(self.selected_folder)
            .and_then(|(a, f)| self.accounts.get(a)?.folders.get(f));
        match folder.and_then(|f| f.role.as_deref()) {
            Some("drafts") => FolderKind::Drafts,
            _ => FolderKind::Other,
        }
    }

    /// Compose as a draft. `None` before the first edit.
    fn draft_snapshot(&self) -> Option<Draft> {
        let id = self.compose_draft.id.clone()?;
        let acct = self.accounts.get(self.compose_account)?;
        // The list the picker shows (`compose_cached_from`), so the index
        // means the address the user chose.
        let addresses = &self.compose_cached_from;
        let from = addresses
            .get(self.compose_from)
            .or_else(|| addresses.first())
            .cloned()
            .unwrap_or_default();
        Some(Draft {
            id,
            account_id: acct.config.id.clone(),
            from,
            to: self.compose_to.clone(),
            cc: self.compose_draft.cc.clone(),
            bcc: self.compose_draft.bcc.clone(),
            subject: self.compose_subject.clone(),
            body: self.compose_body.text(),
            in_reply_to: self.compose_in_reply_to.clone(),
            references: self.compose_references.clone(),
            responds_to: self.compose_responds_to.clone(),
        })
    }

    /// Compose's attachments if the saved draft doesn't have them yet.
    fn take_changed_attachments(&mut self) -> Option<Vec<AttachmentData>> {
        match std::mem::replace(&mut self.compose_draft.attachments, Attachments::Saved) {
            Attachments::Changed => Some(self.compose_attachments.clone()),
            Attachments::Saved => None,
        }
    }

    /// The account's client and Drafts mailbox, if it's connected.
    fn push_target(&self, account: usize) -> Option<(JmapClient, String)> {
        let acct = self.accounts.get(account)?;
        Some((acct.client.clone()?, find_by_role(&acct.folders, "drafts")?))
    }

    fn save_task(&mut self, push: Push) -> Task<Message> {
        let (Some(draft), Some(cache)) = (self.draft_snapshot(), self.cache.clone()) else {
            return Task::none();
        };
        let attachments = self.take_changed_attachments();
        let due = match push {
            Push::Now => true,
            Push::WhenDue => self
                .compose_draft
                .last_push
                .is_none_or(|at| at.elapsed() >= PUSH_INTERVAL),
        };
        let target = due
            .then(|| self.push_target(self.compose_account))
            .flatten();
        if target.is_some() {
            self.compose_draft.last_push = Some(Instant::now());
        }
        cosmic::task::future(async move {
            let result = save(&cache, draft, attachments, target).await;
            Message::Draft(DraftMsg::Saved(result))
        })
    }
}

/// Save a draft here, with its attachments if given, then push it to
/// `target` if given. A failed push is only logged: the draft is safe here
/// and goes up with the next push, or when the account next connects.
async fn save(
    cache: &CacheHandle,
    draft: Draft,
    attachments: Option<Vec<AttachmentData>>,
    target: Option<(JmapClient, String)>,
) -> Result<Option<PushNotice>, String> {
    let id = draft.id.clone();
    let failed =
        |e: neverlight_mail_core::store::CacheError| format!("Couldn't save the draft: {e}");
    cache.save_draft(draft).await.map_err(failed)?;
    if let Some(attachments) = attachments {
        cache
            .set_draft_attachments(id.clone(), attachments)
            .await
            .map_err(failed)?;
    }
    let Some((client, mailbox)) = target else {
        return Ok(None);
    };
    match drafts::push(&client, cache, &id, &mailbox).await {
        Ok(pushed) => Ok(pushed.and_then(|p| p.notice)),
        Err(e) => {
            log::warn!("Draft push failed: {e}");
            Ok(None)
        }
    }
}
