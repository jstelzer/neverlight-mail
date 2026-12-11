//! Drafts (#10): compose saves on this device a moment after each edit,
//! pushes to the Drafts mailbox now and then, and sends or discards through
//! core. Esc keeps the draft; `e` on a Drafts-folder message edits it.
//! Ctrl-A attaches a file by path (#38).

use std::time::{Duration, Instant};

use neverlight_mail_core::attachment;
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::drafts::{
    self, AttachmentLimits, Discarded, Draft, DraftId, SavedDraft, SendMailboxes,
};
use neverlight_mail_core::mailbox::{self, find_by_role};
use neverlight_mail_core::models::AttachmentData;
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::submit;
use ratatui_textarea::TextArea;

use super::{App, BgResult, Phase};
use crate::compose::{Attachments, ComposeDraft, ComposeField, ComposeState, ComposeStep};

/// Compose's keys, for the status line.
pub(super) const COMPOSE_KEYS: &str =
    "Ctrl-S send, Ctrl-A attach, Esc close (keeps the draft), Ctrl-X discard";

/// How long after an edit compose saves.
const SAVE_DELAY: Duration = Duration::from_millis(1500);
/// The most often compose pushes to the server while typing.
const PUSH_INTERVAL: Duration = Duration::from_secs(30);

pub enum DraftResult {
    /// The save delay after edit number `.0` ran out.
    SaveDue(u64),
    Saved(Result<(), String>),
    /// A file read for Ctrl-A.
    Attached(Result<AttachmentData, String>),
    Resumed(Result<Box<SavedDraft>, String>),
    /// `Ok(Some(why))`: discarded here, but the server copy stayed.
    Discarded(Result<Option<String>, String>),
    Sent(Result<(), String>),
    /// Work nobody waits on, for the log.
    Background(Result<String, String>),
}

enum Push {
    /// Only when the last push is older than `PUSH_INTERVAL`.
    WhenDue,
    Now,
}

impl App {
    pub(super) fn apply_draft(&mut self, result: DraftResult) {
        match result {
            DraftResult::SaveDue(edit) => {
                let current = self
                    .compose
                    .as_ref()
                    .is_some_and(|s| s.draft.id.is_some() && s.draft.edits == edit);
                if current {
                    self.spawn_save(Push::WhenDue);
                }
            }
            DraftResult::Saved(Ok(())) => {}
            DraftResult::Saved(Err(e)) => {
                // Save the attachments again with the next save.
                if let Some(state) = self.compose.as_mut() {
                    state.draft.attachments = Attachments::Changed;
                }
                log::error!("{e}");
                self.status = e;
            }
            DraftResult::Attached(Ok(file)) => self.attach(file),
            DraftResult::Attached(Err(e)) => self.status = e,
            DraftResult::Resumed(Ok(saved)) => self.open_resumed(*saved),
            DraftResult::Resumed(Err(e)) => self.status = e,
            DraftResult::Discarded(result) => {
                self.status = match result {
                    Ok(None) => "Draft discarded.".into(),
                    Ok(Some(why)) => {
                        format!("Draft discarded here; still in Drafts on the server: {why}")
                    }
                    Err(e) => format!("Couldn't discard the draft: {e}"),
                };
            }
            DraftResult::Sent(Ok(())) => {
                self.phase = Phase::Idle;
                self.compose = None;
                self.status = "Message sent.".into();
            }
            DraftResult::Sent(Err(e)) => {
                // The draft stays saved: send again, or Esc to keep it.
                self.phase = Phase::Error;
                if let Some(state) = self.compose.as_mut() {
                    state.step = ComposeStep::Editing;
                    state.draft.attachments = Attachments::Changed;
                }
                self.status = format!("Send error: {e}");
            }
            DraftResult::Background(Ok(done)) => log::info!("{done}"),
            DraftResult::Background(Err(e)) => log::warn!("{e}"),
        }
    }

    /// The user changed compose: start the draft if needed, and save it a
    /// moment after the last edit.
    pub(super) fn draft_edited(&mut self) {
        let Some(state) = self.compose.as_mut() else {
            return;
        };
        state.draft.id.get_or_insert_with(DraftId::new);
        state.draft.edits += 1;
        let edit = state.draft.edits;
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(SAVE_DELAY).await;
            let _ = tx.send(BgResult::Draft(DraftResult::SaveDue(edit)));
        });
    }

    /// Read the file at `path` (`~/` is your home directory) to attach it.
    pub(super) fn spawn_attach(&mut self, path: &str) {
        let path = path.trim();
        if path.is_empty() {
            self.status = format!("No file given — {COMPOSE_KEYS}");
            return;
        }
        let path = match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
            (Some(rest), Some(home)) => std::path::PathBuf::from(home).join(rest),
            _ => std::path::PathBuf::from(path),
        };
        self.status = format!("Reading {}…", path.display());
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let result = attachment::read_file(&path).await;
            let _ = tx.send(BgResult::Draft(DraftResult::Attached(result)));
        });
    }

    /// Add a file read for Ctrl-A, unless compose closed meanwhile or it
    /// is over a size limit: the server's, when the account is connected,
    /// and what a draft keeps here (#99).
    fn attach(&mut self, file: AttachmentData) {
        let Some(account) = self.compose.as_ref().map(|s| self.compose_account(s)) else {
            return;
        };
        let limits = self.accounts[account]
            .client
            .as_ref()
            .map_or(AttachmentLimits::LOCAL, |c| c.attachment_limits());
        let Some(state) = self.compose.as_mut() else {
            return;
        };
        let attached: u64 = state.attachments.iter().map(|a| a.data.len() as u64).sum();
        if let Err(refusal) = limits.check(attached, &file.filename, file.data.len() as u64) {
            self.status = format!("Not attached: {refusal}");
            return;
        }
        self.status = format!("Attached {} — {COMPOSE_KEYS}", file.filename);
        state.attachments.push(file);
        state.selected_attachment = state.attachments.len() - 1;
        state.draft.attachments = Attachments::Changed;
        self.draft_edited();
    }

    /// Esc: close compose, keeping the draft, saved here and pushed to Drafts.
    pub(super) fn close_compose(&mut self) {
        let edited = self.compose.as_ref().is_some_and(|s| s.draft.id.is_some());
        if edited {
            self.spawn_save(Push::Now);
            self.status = "Draft saved.".into();
        } else {
            self.status = "Compose closed.".into();
        }
        self.compose = None;
    }

    /// Close compose and delete the draft here and on the server.
    pub(super) fn discard_compose(&mut self) {
        let Some(state) = self.compose.take() else {
            return;
        };
        let account = self.compose_account(&state);
        let Some(id) = state.draft.id else {
            self.status = "Draft discarded.".into();
            return;
        };
        let client = self.accounts[account].client.clone();
        let (cache, tx) = (self.cache.clone(), self.bg_tx.clone());
        tokio::spawn(async move {
            let result = match client {
                Some(client) => match drafts::discard(&client, &cache, &id).await {
                    Ok(Discarded::Everywhere) => Ok(None),
                    Ok(Discarded::ServerCopyLeft { failure, .. }) => Ok(Some(failure.message)),
                    Err(e) => Err(e.to_string()),
                },
                None => match cache.discard_draft(id).await {
                    Ok(None) => Ok(None),
                    Ok(Some(_)) => Ok(Some("not connected".into())),
                    Err(e) => Err(e.to_string()),
                },
            };
            let _ = tx.send(BgResult::Draft(DraftResult::Discarded(result)));
        });
    }

    /// Ctrl-S: save compose as a draft (so a failed send leaves it saved),
    /// then send the draft.
    pub(super) fn spawn_send(&mut self) {
        let Some(state) = self.compose.as_mut() else {
            return;
        };
        state.draft.id.get_or_insert_with(DraftId::new);
        let Some((account, draft)) = self.draft_snapshot() else {
            return;
        };
        let Some(client) = self.accounts[account].client.clone() else {
            self.status = "No connection — cannot send".into();
            return;
        };
        let attachments = self.take_changed_attachments();
        let folders = &self.accounts[account].folders;
        let known = find_by_role(folders, "drafts").zip(find_by_role(folders, "sent"));
        if let Some(state) = self.compose.as_mut() {
            state.step = ComposeStep::Sending;
        }
        let (cache, tx) = (self.cache.clone(), self.bg_tx.clone());
        self.status = "Sending…".into();
        tokio::spawn(async move {
            let result = send(&client, &cache, draft, attachments, known).await;
            let _ = tx.send(BgResult::Draft(DraftResult::Sent(result)));
        });
    }

    /// `e` in the list: open the selected Drafts-folder message in compose,
    /// this device's copy if it has one, else the server's.
    pub(super) fn edit_draft(&mut self) {
        let folder = self.accounts[self.active_account]
            .folders
            .get(self.selected_folder);
        if folder.and_then(|f| f.role.as_deref()) != Some("drafts") {
            self.status = "e edits a draft: open the Drafts folder".into();
            return;
        }
        let Some((msg, _)) = self.reply_target() else {
            return;
        };
        let Some(client) = self.accounts[self.active_account].client.clone() else {
            self.status = "No connection — cannot open the draft".into();
            return;
        };
        let (cache, tx) = (self.cache.clone(), self.bg_tx.clone());
        self.status = "Opening the draft…".into();
        tokio::spawn(async move {
            let result = drafts::resume(&client, &cache, &msg.account_id, &msg.email_id)
                .await
                .map(Box::new)
                .map_err(|e| format!("Couldn't open the draft: {e}"));
            let _ = tx.send(BgResult::Draft(DraftResult::Resumed(result)));
        });
    }

    /// Push the account's drafts saved offline or before the app quit.
    pub(super) fn spawn_push_pending_drafts(&self, account: usize) {
        let Some((client, mailbox)) = self.push_target(account) else {
            return;
        };
        let account_id = self.accounts[account].config.id.clone();
        let (cache, tx) = (self.cache.clone(), self.bg_tx.clone());
        tokio::spawn(async move {
            let result = drafts::push_pending(&client, &cache, &account_id, &mailbox)
                .await
                .map(|n| format!("{account_id}: pushed {n} pending drafts"))
                .map_err(|e| format!("{account_id}: pushing pending drafts failed: {e}"));
            let _ = tx.send(BgResult::Draft(DraftResult::Background(result)));
        });
    }

    fn open_resumed(&mut self, saved: SavedDraft) {
        let d = saved.draft;
        let mut body = TextArea::new(d.body.lines().map(String::from).collect());
        body.set_cursor_line_style(ratatui::style::Style::default());
        self.compose = Some(ComposeState {
            account_id: Some(d.account_id),
            to: d.to,
            cc: d.cc,
            subject: d.subject,
            body,
            attachments: saved.attachments,
            selected_attachment: 0,
            in_reply_to: d.in_reply_to,
            references: d.references,
            responds_to: d.responds_to,
            active_field: ComposeField::Body,
            step: ComposeStep::Editing,
            draft: ComposeDraft {
                id: Some(d.id),
                edits: 0,
                last_push: Some(Instant::now()),
                from: d.from,
                attachments: Attachments::Saved,
            },
        });
        self.status = format!("Draft — {COMPOSE_KEYS}");
    }

    fn compose_account(&self, state: &ComposeState) -> usize {
        state
            .account_id
            .as_deref()
            .and_then(|id| self.account_idx_by_id(id))
            .unwrap_or(self.active_account)
    }

    /// Compose as a draft, with its account. `None` before the first edit.
    fn draft_snapshot(&self) -> Option<(usize, Draft)> {
        let state = self.compose.as_ref()?;
        let id = state.draft.id.clone()?;
        let account = self.compose_account(state);
        let draft = Draft {
            id,
            account_id: self.accounts.get(account)?.config.id.clone(),
            from: state.draft.from.clone(),
            to: state.to.clone(),
            cc: state.cc.clone(),
            subject: state.subject.clone(),
            body: state.body.lines().join("\n"),
            in_reply_to: state.in_reply_to.clone(),
            references: state.references.clone(),
            responds_to: state.responds_to.clone(),
        };
        Some((account, draft))
    }

    /// The account's client and Drafts mailbox, if it's connected and its
    /// folders are loaded.
    fn push_target(&self, account: usize) -> Option<(JmapClient, String)> {
        let acct = self.accounts.get(account)?;
        Some((acct.client.clone()?, find_by_role(&acct.folders, "drafts")?))
    }

    /// Compose's attachments if the saved draft doesn't have them yet.
    fn take_changed_attachments(&mut self) -> Option<Vec<AttachmentData>> {
        let state = self.compose.as_mut()?;
        match std::mem::replace(&mut state.draft.attachments, Attachments::Saved) {
            Attachments::Changed => Some(state.attachments.clone()),
            Attachments::Saved => None,
        }
    }

    fn spawn_save(&mut self, push: Push) {
        let Some((account, draft)) = self.draft_snapshot() else {
            return;
        };
        let target = self.push_target(account);
        let Some(state) = self.compose.as_mut() else {
            return;
        };
        let due = match push {
            Push::Now => true,
            Push::WhenDue => state
                .draft
                .last_push
                .is_none_or(|at| at.elapsed() >= PUSH_INTERVAL),
        };
        let target = target.filter(|_| due);
        if target.is_some() {
            state.draft.last_push = Some(Instant::now());
        }
        let attachments = self.take_changed_attachments();
        let (cache, tx) = (self.cache.clone(), self.bg_tx.clone());
        tokio::spawn(async move {
            let result = save(&cache, draft, attachments, target).await;
            let _ = tx.send(BgResult::Draft(DraftResult::Saved(result)));
        });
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
) -> Result<(), String> {
    let id = draft.id.clone();
    cache
        .save_draft(draft)
        .await
        .map_err(|e| format!("Couldn't save the draft: {e}"))?;
    if let Some(attachments) = attachments {
        cache
            .set_draft_attachments(id.clone(), attachments)
            .await
            .map_err(|e| format!("Couldn't save the attachments: {e}"))?;
    }
    if let Some((client, mailbox)) = target
        && let Err(e) = drafts::push(&client, cache, &id, &mailbox).await
    {
        log::warn!("Draft push failed: {e}");
    }
    Ok(())
}

/// Send a draft. `mailboxes` are the account's Drafts and Sent IDs, fetched
/// here if its folders aren't loaded.
async fn send(
    client: &JmapClient,
    cache: &CacheHandle,
    mut draft: Draft,
    attachments: Option<Vec<AttachmentData>>,
    mailboxes: Option<(String, String)>,
) -> Result<(), String> {
    let (drafts_mailbox, sent_mailbox) = match mailboxes {
        Some(known) => known,
        None => {
            let folders = mailbox::fetch_all(client)
                .await
                .map_err(|e| format!("Couldn't fetch folders: {e}"))?;
            find_by_role(&folders, "drafts")
                .zip(find_by_role(&folders, "sent"))
                .ok_or("This account has no Drafts or Sent folder")?
        }
    };
    let identities = submit::get_identities(client)
        .await
        .map_err(|e| format!("Couldn't fetch sending identities: {e}"))?;
    if draft.from.is_empty() {
        // No address configured: the server's identity supplies one.
        if let Some((_, from)) = submit::resolve_sender(&identities, None) {
            draft.from = from;
        }
    }
    let id = draft.id.clone();
    save(cache, draft, attachments, None).await?;
    let mailboxes = SendMailboxes {
        drafts: &drafts_mailbox,
        sent: &sent_mailbox,
    };
    drafts::send(client, cache, &id, &identities, mailboxes)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}
