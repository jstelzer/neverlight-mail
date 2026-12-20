use cosmic::app::Task;
use cosmic::widget::text_editor;

use super::drafts::ComposeDraft;
use super::{AppModel, ComposePhase, Message};
use neverlight_mail_core::attachment;
use neverlight_mail_core::drafts::{AttachmentLimits, RespondsTo};
use neverlight_mail_core::models::AttachmentData;
use neverlight_mail_core::reply::{self, Own};

use crate::dnd_models::DraggedFiles;
use crate::ui::compose_dialog::ComposeMode;

/// `r` replies, `R` (Shift-r) replies to all.
impl AppModel {
    /// To changed: keep it, save the draft, look up what's typed (#179).
    pub(super) fn update_compose_to(&mut self, to: String) -> Task<Message> {
        self.compose_to = to;
        let edited = self.draft_edited();
        Task::batch([edited, self.suggest(crate::app::RecipientField::To)])
    }

    /// Add `files` to the compose attachments, each only if it fits the
    /// compose account's limits: the server's when it's connected, and what
    /// a draft keeps here (#99). Returns why each refused file was refused.
    fn attach_within_limits(&mut self, files: Vec<AttachmentData>) -> Vec<String> {
        let limits = self
            .accounts
            .get(self.compose_account)
            .and_then(|a| a.client.as_ref())
            .map_or(AttachmentLimits::LOCAL, |c| c.attachment_limits());
        let mut attached: u64 = self
            .compose_attachments
            .iter()
            .map(|a| a.data.len() as u64)
            .sum();
        let mut refused = Vec::new();
        for file in files {
            let size = file.data.len() as u64;
            match limits.check(attached, &file.filename, size) {
                Ok(()) => {
                    attached += size;
                    self.compose_attachments.push(file);
                }
                Err(refusal) => refused.push(refusal.to_string()),
            }
        }
        refused
    }

    /// What reply and forward act on: the active email of the open
    /// conversation with its body and attachments, or else the selected
    /// row's newest email with no body yet.
    pub(super) fn reply_target(
        &self,
    ) -> Option<(
        neverlight_mail_core::models::MessageSummary,
        String,
        Vec<AttachmentData>,
    )> {
        let entry = self
            .active_conversation_id
            .as_ref()
            .and_then(|id| self.conversation.iter().find(|e| &e.email_id == id));
        if let Some(entry) = entry {
            return Some((
                entry.summary.clone(),
                entry.plain_body.clone(),
                entry.attachments.clone(),
            ));
        }
        let thread = self.threads.get(self.selected_thread?)?;
        Some((thread.latest.clone(), String::new(), Vec::new()))
    }

    /// An empty new message from the active account; a `mailto:` link
    /// (#330) fills it in after.
    pub(super) fn open_new_compose(&mut self) {
        self.compose_mode = ComposeMode::New;
        self.compose_account = self.active_account.unwrap_or(0);
        self.compose_from = 0;
        self.compose_to.clear();
        self.compose_subject.clear();
        self.compose_body = text_editor::Content::new();
        self.compose_in_reply_to = None;
        self.compose_references = None;
        self.compose_responds_to = None;
        self.compose_attachments.clear();
        self.compose_error = None;
        self.compose_draft = Default::default();
        self.compose_phase = ComposePhase::Open;
        self.clear_suggestions();
        self.refresh_compose_cache();
    }

    pub(super) fn handle_compose(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ComposeNew => {
                if self.setup_model.is_some() || self.compose_phase.is_open() {
                    return Task::none();
                }
                self.open_new_compose();
            }

            Message::ComposeReply(scope) => {
                if self.setup_model.is_some() || self.compose_phase.is_open() {
                    return Task::none();
                }
                let Some((msg, body_text, _)) = self.reply_target() else {
                    return Task::none();
                };

                self.compose_mode = ComposeMode::Reply;
                self.compose_account = self
                    .account_index(&msg.account_id)
                    .unwrap_or(self.active_account.unwrap_or(0));
                let own = Own {
                    configured: self
                        .accounts
                        .get(self.compose_account)
                        .map_or(&[], |a| a.config.email_addresses.as_slice()),
                    identities: &[],
                };
                let to = reply::recipients((&msg).into(), scope, own);
                self.compose_to = to.to;

                let subj = &msg.subject;
                self.compose_subject = if subj.starts_with("Re: ") {
                    subj.clone()
                } else {
                    format!("Re: {subj}")
                };

                let date = neverlight_mail_core::datefmt::full_date(msg.timestamp, &msg.date);
                let quoted = quote_body(&body_text, &msg.from, &date);
                self.compose_body = text_editor::Content::with_text(&format!("\n\n{quoted}"));

                self.compose_in_reply_to = Some(msg.message_id.clone());
                self.compose_responds_to = Some(RespondsTo::Reply {
                    email_id: msg.email_id.clone(),
                });
                self.compose_references = Some(build_references(
                    msg.in_reply_to.as_deref(),
                    &msg.message_id,
                ));
                self.compose_attachments.clear();
                self.compose_error = None;
                self.compose_draft = ComposeDraft::with_copies(to.cc, String::new());
                self.compose_phase = ComposePhase::Open;
                self.clear_suggestions();
                self.refresh_compose_cache();
            }

            Message::ComposeForward => {
                if self.setup_model.is_some() || self.compose_phase.is_open() {
                    return Task::none();
                }
                let Some((msg, body_text, fwd_attachments)) = self.reply_target() else {
                    return Task::none();
                };

                self.compose_mode = ComposeMode::Forward;
                self.compose_account = self
                    .account_index(&msg.account_id)
                    .unwrap_or(self.active_account.unwrap_or(0));
                self.compose_to.clear();

                let subj = &msg.subject;
                self.compose_subject = if subj.starts_with("Fwd: ") {
                    subj.clone()
                } else {
                    format!("Fwd: {subj}")
                };

                let date = neverlight_mail_core::datefmt::full_date(msg.timestamp, &msg.date);
                let fwd = forward_body(&body_text, &msg.from, &date, &msg.subject);
                self.compose_body = text_editor::Content::with_text(&format!("\n\n{fwd}"));

                self.compose_in_reply_to = None;
                self.compose_references = None;
                self.compose_responds_to = Some(RespondsTo::Forward {
                    email_id: msg.email_id.clone(),
                });
                self.compose_attachments = fwd_attachments;
                self.compose_error = None;
                self.compose_draft = Default::default();
                self.compose_phase = ComposePhase::Open;
                self.clear_suggestions();
                self.refresh_compose_cache();
            }

            Message::ComposeAccountChanged(i) => {
                let old = std::mem::replace(&mut self.compose_account, i);
                self.compose_from = 0;
                self.refresh_compose_cache();
                return self.draft_account_changed(old);
            }
            Message::ComposeFromChanged(i) => {
                self.compose_from = i;
                return self.draft_edited();
            }
            Message::ComposeToChanged(v) => return self.update_compose_to(v),
            Message::ComposeSubjectChanged(v) => {
                self.compose_subject = v;
                return self.draft_edited();
            }
            Message::ComposeBodyAction(action) => {
                let edit = action.is_edit();
                self.compose_body.perform(action);
                if edit {
                    return self.draft_edited();
                }
            }

            Message::ComposeAttach => {
                return cosmic::task::future(pick_attachments());
            }

            Message::ComposeAttachLoaded(Ok(files)) => {
                let refused = self.attach_within_limits(files);
                self.compose_error =
                    (!refused.is_empty()).then(|| format!("Not attached: {}", refused.join("; ")));
                return self.attachments_edited();
            }
            Message::ComposeAttachLoaded(Err(e)) => {
                self.compose_error = Some(e);
            }

            Message::ComposeRemoveAttachment(i) => {
                if i < self.compose_attachments.len() {
                    self.compose_attachments.remove(i);
                    return self.attachments_edited();
                }
            }

            Message::ComposeDragEnter => {
                self.compose_drag_hover = true;
            }
            Message::ComposeDragLeave => {
                self.compose_drag_hover = false;
            }
            #[cfg(target_os = "linux")]
            Message::ComposeFileTransfer(key) => {
                self.compose_drag_hover = false;
                return cosmic::task::future(async move {
                    let result = async {
                        let ft = ashpd::documents::FileTransfer::new().await?;
                        ft.retrieve_files(&key).await
                    }
                    .await;
                    Message::ComposeFileTransferResolved(
                        result.map_err(|e| format!("Portal file transfer failed: {e}")),
                    )
                });
            }
            #[cfg(target_os = "linux")]
            Message::ComposeFileTransferResolved(Ok(paths)) => {
                return cosmic::task::future(async move { read_paths_as_attachments(paths).await });
            }
            #[cfg(target_os = "linux")]
            Message::ComposeFileTransferResolved(Err(e)) => {
                self.compose_error = Some(e);
            }
            Message::ComposeFilesDropped(DraggedFiles(uri_list)) => {
                self.compose_drag_hover = false;
                let paths = parse_uri_list(&uri_list);
                if paths.is_empty() {
                    return Task::none();
                }
                return cosmic::task::future(async move { read_paths_as_attachments(paths).await });
            }

            Message::ComposeSend => return self.send_compose(),
            Message::ComposeCancel => return self.close_compose(),

            _ => {}
        }
        Task::none()
    }
}

fn quote_body(body: &str, from: &str, date: &str) -> String {
    let mut out = format!("On {date}, {from} wrote:\n");
    for line in body.lines() {
        out.push_str("> ");
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn forward_body(body: &str, from: &str, date: &str, subject: &str) -> String {
    let mut out = String::from("---------- Forwarded message ----------\n");
    out.push_str(&format!("From: {from}\n"));
    out.push_str(&format!("Date: {date}\n"));
    out.push_str(&format!("Subject: {subject}\n\n"));
    out.push_str(body);
    out
}

fn build_references(in_reply_to: Option<&str>, message_id: &str) -> String {
    match in_reply_to {
        Some(irt) => format!("{irt} {message_id}"),
        None => message_id.to_string(),
    }
}

/// Parse a text/uri-list string into local file paths.
fn parse_uri_list(uri_list: &str) -> Vec<String> {
    uri_list
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let url = url::Url::parse(line).ok()?;
            let path = url.to_file_path().ok()?;
            Some(path.to_string_lossy().into_owned())
        })
        .collect()
}

/// Read a list of file paths into AttachmentData.
async fn read_paths_as_attachments(paths: Vec<String>) -> Message {
    let mut attachments = Vec::new();
    for p in &paths {
        match attachment::read_file(std::path::Path::new(p)).await {
            Ok(a) => attachments.push(a),
            Err(e) => return Message::ComposeAttachLoaded(Err(e)),
        }
    }
    Message::ComposeAttachLoaded(Ok(attachments))
}

/// Ask the XDG file chooser portal for files and read them as attachments.
#[cfg(target_os = "linux")]
async fn pick_attachments() -> Message {
    use cosmic::dialog::file_chooser;

    let dialog = file_chooser::open::Dialog::new().title("Attach files");
    match dialog.open_files().await {
        Ok(response) => {
            let mut attachments = Vec::new();
            for url in response.urls() {
                let path = match url.to_file_path() {
                    Ok(p) => p,
                    Err(_) => continue,
                };
                match attachment::read_file(&path).await {
                    Ok(a) => attachments.push(a),
                    Err(e) => return Message::ComposeAttachLoaded(Err(e)),
                }
            }
            Message::ComposeAttachLoaded(Ok(attachments))
        }
        Err(file_chooser::Error::Cancelled) => Message::Noop,
        Err(e) => Message::ComposeAttachLoaded(Err(format!("File picker error: {e}"))),
    }
}

/// The file chooser goes through the XDG desktop portal, which only Linux has.
#[cfg(not(target_os = "linux"))]
async fn pick_attachments() -> Message {
    Message::ComposeAttachLoaded(Err(
        "Attaching files needs the XDG desktop portal (Linux only)".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_uri_list_basic() {
        let input = "file:///home/user/doc.pdf\nfile:///tmp/photo.jpg\n";
        let paths = parse_uri_list(input);
        assert_eq!(paths, vec!["/home/user/doc.pdf", "/tmp/photo.jpg"]);
    }

    #[test]
    fn parse_uri_list_skips_comments_and_blanks() {
        let input = "# this is a comment\n\nfile:///home/user/doc.pdf\n\n# another comment\n";
        let paths = parse_uri_list(input);
        assert_eq!(paths, vec!["/home/user/doc.pdf"]);
    }

    #[test]
    fn parse_uri_list_skips_non_file_uris() {
        let input = "https://example.com/file.pdf\nfile:///home/user/doc.pdf\n";
        let paths = parse_uri_list(input);
        assert_eq!(paths, vec!["/home/user/doc.pdf"]);
    }

    #[test]
    fn parse_uri_list_handles_spaces_in_paths() {
        let input = "file:///home/user/my%20documents/report.pdf\n";
        let paths = parse_uri_list(input);
        assert_eq!(paths, vec!["/home/user/my documents/report.pdf"]);
    }

    #[test]
    fn parse_uri_list_empty_input() {
        assert!(parse_uri_list("").is_empty());
        assert!(parse_uri_list("   \n  \n").is_empty());
    }

    #[test]
    fn parse_uri_list_trims_whitespace() {
        let input = "  file:///home/user/doc.pdf  \n";
        let paths = parse_uri_list(input);
        assert_eq!(paths, vec!["/home/user/doc.pdf"]);
    }
}
