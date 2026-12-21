//! The open conversation: apply a loaded one and show it.

use neverlight_mail_core::error::Failure;
use neverlight_mail_core::masked_email;
use neverlight_mail_core::policy::Doing;

use crate::app::{App, ConversationEmail, Lane, Phase};

impl App {
    pub(super) fn apply_conversation(
        &mut self,
        account_id: String,
        lane_epoch: u64,
        thread_id: String,
        result: Result<Vec<ConversationEmail>, Failure>,
    ) {
        if lane_epoch != self.lane_epoch(Lane::Message)
            || self.open_thread.as_deref() != Some(thread_id.as_str())
        {
            self.diagnostics.toc_drift_count = self.diagnostics.toc_drift_count.saturating_add(1);
            return;
        }
        match result {
            Ok(emails) => {
                self.phase = Phase::Idle;
                self.show_conversation(emails);
            }
            Err(e) => {
                self.phase = Phase::Error;
                self.status = format!("Conversation error: {e}");
                if self.body_text.is_none() {
                    self.body_text = Some(format!("Error: {e}"));
                }
                if let Some(account_idx) = self.account_idx_by_id(&account_id) {
                    self.handle_failure(account_idx, &e, Doing::Sync);
                }
            }
        }
    }

    /// Render a conversation into the body pane, oldest first.
    pub(super) fn show_conversation(&mut self, emails: Vec<ConversationEmail>) {
        let masked = self.active().masked.list();
        let mut text = String::new();
        for (i, email) in emails.iter().enumerate() {
            if i > 0 {
                text.push_str("\n\n────────────────────────────────────────\n\n");
            }
            let m = &email.summary;
            let date = neverlight_mail_core::datefmt::full_date(m.timestamp, &m.date);
            text.push_str(&format!("From: {}\nDate: {date}\n", m.from));
            if let Some(found) = masked_email::sent_to(masked, &m.to, &m.cc) {
                text.push_str(&crate::app::masked_email::sent_to_line(found));
                text.push('\n');
            }
            if i == 0 {
                text.push_str(&format!("Subject: {}\n", m.subject));
            }
            text.push('\n');
            text.push_str(&email.body);
            for att in email.attachments.iter().filter(|a| a.is_text()) {
                text.push_str(&crate::app::attachments::inline_text(att));
            }
        }
        let keep_scroll = self.body_text.is_some();
        self.body_text = Some(text);
        if !keep_scroll {
            self.body_scroll = 0;
        }
        self.attachment_info = emails
            .iter()
            .flat_map(|e| &e.attachments)
            .map(|a| (a.filename.clone(), a.mime_type.clone(), a.data.len()))
            .collect();
        self.image_protos.clear();
        self.image_index = 0;
        if let Some(picker) = &self.picker {
            for att in emails.iter().flat_map(|e| &e.attachments) {
                if !att.is_image() {
                    continue;
                }
                let Ok(img) = image::load_from_memory(&att.data) else {
                    continue;
                };
                let proto = picker.new_resize_protocol(img);
                self.image_protos
                    .push(ratatui_image::thread::ThreadProtocol::new(
                        self.img_resize_tx.clone(),
                        Some(proto),
                    ));
            }
        }
        if let Some(first) = emails.first() {
            self.status = format!("{} ({} messages)", first.summary.subject, emails.len());
        }
        self.conversation = emails;
        self.refit_attachment_list();
        self.show_trusted();
    }
}
