//! Making a masked address (#177): the dialog's New address form, sent to
//! the server; the new address is listed, highlighted and copied.

use cosmic::app::Task;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::masked_email::{self, MaskedEmail, NewMaskedEmail};
use neverlight_mail_core::policy::Doing;

use super::{MaskedEmails, MaskedMsg, Sending};
use crate::app::{AppModel, Message};

impl AppModel {
    pub(super) fn create_masked_email(&mut self) -> Task<Message> {
        let Some(dialog) = self.masked_dialog.as_mut() else {
            return Task::none();
        };
        if dialog.creating == Sending::Yes {
            return Task::none();
        }
        let new = match NewMaskedEmail::for_site(&dialog.new_site, &dialog.new_note) {
            Ok(new) => new,
            Err(why) => {
                dialog.error = Some(why.to_string());
                return Task::none();
            }
        };
        let account_id = dialog.account_id.clone();
        let Some(client) = self.client_for_account(&account_id) else {
            if let Some(dialog) = self.masked_dialog.as_mut() {
                dialog.error = Some("The account isn't connected".into());
            }
            return Task::none();
        };
        if let Some(dialog) = self.masked_dialog.as_mut() {
            dialog.creating = Sending::Yes;
            dialog.error = None;
        }
        cosmic::task::future(async move {
            let (result, failure) = match masked_email::create(&client, &new).await {
                Ok(made) => (Ok(made), None),
                Err(masked_email::MaskedEmailError::Server(e)) => {
                    let failure = Failure::from(e);
                    (Err(failure.to_string()), Some(failure))
                }
                Err(refused) => (Err(refused.to_string()), None),
            };
            Message::MaskedEmail(MaskedMsg::Created {
                account_id,
                result,
                failure,
            })
        })
    }

    /// A new address: listed and highlighted, the form cleared, and the
    /// address on the clipboard, ready to paste into the site's sign-up.
    pub(super) fn masked_email_created(
        &mut self,
        account_id: String,
        result: Result<MaskedEmail, String>,
        failure: Option<Failure>,
    ) -> Task<Message> {
        if let Some(dialog) = self.masked_dialog.as_mut() {
            dialog.creating = Sending::No;
        }
        let Some(idx) = self.account_index(&account_id) else {
            return Task::none();
        };
        let made = match result {
            Ok(made) => made,
            Err(why) => {
                if let Some(dialog) = self.masked_dialog.as_mut() {
                    dialog.error = Some(format!("Couldn't make it: {why}"));
                }
                return match failure {
                    Some(failure) => self.handle_failure(idx, &failure, Doing::Action),
                    None => Task::none(),
                };
            }
        };
        if let Some(dialog) = self.masked_dialog.as_mut() {
            dialog.highlight = Some(made.id.clone());
            dialog.new_site.clear();
            dialog.new_note.clear();
        }
        let acct = &mut self.accounts[idx];
        // A read sent before this is stale (#256).
        acct.masked_reads.changed();
        let list = match &mut acct.masked {
            MaskedEmails::Known(list) => list,
            other => {
                *other = MaskedEmails::Known(Vec::new());
                let MaskedEmails::Known(list) = other else {
                    return Task::none();
                };
                list
            }
        };
        list.push(made.clone());
        self.status_message = format!("Made {} and copied it", made.email);
        let mut tasks = vec![cosmic::iced::clipboard::write(made.email)];
        if let Some(cache) = self.cache.clone() {
            let list = list.clone();
            tasks.push(cosmic::task::future(async move {
                if let Err(e) = cache.save_masked_emails(account_id, list).await {
                    log::warn!("Caching masked addresses failed: {e}");
                }
                Message::Noop
            }));
        }
        Task::batch(tasks)
    }
}
