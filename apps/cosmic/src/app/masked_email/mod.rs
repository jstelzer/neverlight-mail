//! Masked Email (#177, core `masked_email`): Fastmail's per-site addresses.
//! Each account's list comes from the cache at once and from the server
//! after its folders sync. A message sent to one names the site it was made
//! for; the account header's button, or the message's, opens a dialog to
//! disable, enable, delete or edit them (`edit.rs`). An account signed in with the browser
//! before sign-ins asked for Masked Email's scope (#176) is offered a new
//! sign-in there and in its edit dialog: core's re-authorization.

use cosmic::Element;
use cosmic::app::Task;
use neverlight_mail_core::config::ConfigNeedsInput;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::masked_email::{
    self, MaskedEmail, MaskedEmailAccess, MaskedState, Purpose,
};
use neverlight_mail_core::policy::{Doing, ReadTicket};
use neverlight_mail_core::setup::SetupModel;

use super::{AppModel, Message};

/// What the app knows of an account's masked addresses.
#[derive(Debug, Clone, Default)]
pub enum MaskedEmails {
    /// Not read yet (or the last read failed, with nothing cached).
    #[default]
    Unknown,
    /// Its server, or its credential, doesn't offer Masked Email.
    NotOffered,
    /// Signed in with a browser before sign-ins asked for Masked Email's
    /// scope (#176): a new sign-in may get it.
    SignInAgain,
    Known(Vec<MaskedEmail>),
}

impl MaskedEmails {
    pub fn list(&self) -> &[MaskedEmail] {
        match self {
            MaskedEmails::Known(list) => list,
            _ => &[],
        }
    }

    /// Whether the account header offers the dialog: the list, or the
    /// sign-in that may get it.
    pub fn shown(&self) -> bool {
        matches!(self, MaskedEmails::Known(_) | MaskedEmails::SignInAgain)
    }
}

#[derive(Debug, Clone)]
pub enum MaskedMsg {
    /// The cached list, while the server's is fetched.
    Cached(String, Vec<MaskedEmail>),
    /// The server's list; the ticket is when it was sent (#256).
    Fetched(String, ReadTicket, Result<MaskedEmails, Failure>),
    /// Open the dialog for this account, with this address highlighted.
    Open(String, Option<String>),
    /// Disable or enable at once; delete asks first (`ConfirmDelete`).
    SetState(String, MaskedState),
    ConfirmDelete(String),
    KeepIt,
    Changed {
        account_id: String,
        id: String,
        state: MaskedState,
        result: Result<(), String>,
        failure: Option<Failure>,
    },
    /// The new address's site and note, as typed.
    NewSiteChanged(String),
    NewNoteChanged(String),
    Create,
    Created {
        account_id: String,
        result: Result<MaskedEmail, String>,
        failure: Option<Failure>,
    },
    /// Edit an address's site and note (#250): open its fields, type,
    /// save or cancel.
    Edit(String),
    EditSiteChanged(String),
    EditNoteChanged(String),
    SaveEdit,
    CancelEdit,
    Edited {
        account_id: String,
        id: String,
        result: Result<Purpose, String>,
        failure: Option<Failure>,
    },
    /// Put an address on the clipboard.
    Copy(String),
    /// Sign the account in again with the browser (core's re-auth).
    SignInAgain(String),
    Close,
}

/// The open dialog.
pub struct MaskedDialog {
    pub account_id: String,
    /// The address the message it was opened from was sent to.
    pub highlight: Option<String>,
    /// The address asked about, waiting for Delete or Keep.
    pub confirm_delete: Option<String>,
    /// The address whose change is being sent.
    pub changing: Option<String>,
    /// Why the last change didn't happen.
    pub error: Option<String>,
    /// The new address's fields, as typed.
    pub new_site: String,
    pub new_note: String,
    pub creating: Sending,
    /// The address being edited, if any.
    pub editing: Option<Editing>,
}

/// Whether a new address, or an edit, is being sent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sending {
    #[default]
    No,
    Yes,
}

/// An address whose site and note are being edited (#250), as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editing {
    pub id: String,
    pub site: String,
    pub note: String,
    pub sending: Sending,
}

/// Why the re-authorization dialog is open, for its caption.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReauthReason {
    /// The sign-in was refused or ran out.
    #[default]
    Expired,
    /// Offered for Masked Email (#177); the sign-in still works.
    MaskedEmail,
}

/// The order shown: what still receives mail first, then disabled, then
/// deleted; within each, by site, then address.
pub fn rows(list: &[MaskedEmail]) -> Vec<&MaskedEmail> {
    let rank = |s: MaskedState| match s {
        MaskedState::Enabled | MaskedState::Pending => 0,
        MaskedState::Disabled => 1,
        MaskedState::Deleted => 2,
    };
    let mut rows: Vec<&MaskedEmail> = list.iter().collect();
    rows.sort_by_cached_key(|m| {
        (
            rank(m.state),
            m.site().map(str::to_lowercase),
            m.email.to_lowercase(),
        )
    });
    rows
}

/// What a state means for its mail.
pub fn state_label(state: MaskedState) -> &'static str {
    match state {
        MaskedState::Pending => "New",
        MaskedState::Enabled => "On",
        MaskedState::Disabled => "Off: mail goes to Trash",
        MaskedState::Deleted => "Deleted: mail bounces",
    }
}

/// The line a message to a masked address gets in its header.
pub fn sent_to_line(masked: &MaskedEmail) -> String {
    let site = masked.site().unwrap_or("no site given");
    format!(
        "Your masked address for {site} ({})",
        state_label(masked.state).to_lowercase()
    )
}

impl AppModel {
    /// After an account's folders sync: its cached list now, the server's
    /// when it comes.
    pub(super) fn check_masked_email(&mut self, account_id: &str) -> Task<Message> {
        let Some(idx) = self.account_index(account_id) else {
            return Task::none();
        };
        let acct = &mut self.accounts[idx];
        let Some(client) = acct.client.clone() else {
            return Task::none();
        };
        let access = masked_email::access(&acct.config.auth, &client);
        let account_id = account_id.to_owned();
        let fetched = match access {
            MaskedEmailAccess::NotOffered => {
                acct.masked = MaskedEmails::NotOffered;
                return Task::none();
            }
            MaskedEmailAccess::SignInAgain => {
                acct.masked = MaskedEmails::SignInAgain;
                return Task::none();
            }
            MaskedEmailAccess::Offered => {
                let (read, account_id) = (acct.masked_reads.reading(), account_id.clone());
                cosmic::task::future(async move {
                    // Cached when applied, if no change came since (#256).
                    let result = match masked_email::list(&client).await {
                        Ok(Some(list)) => Ok(MaskedEmails::Known(list)),
                        // The session changed since `access` read it.
                        Ok(None) => Ok(MaskedEmails::NotOffered),
                        Err(e) => Err(Failure::from(e)),
                    };
                    Message::MaskedEmail(MaskedMsg::Fetched(account_id, read, result))
                })
            }
        };
        let Some(cache) = self.cache.clone() else {
            return fetched;
        };
        let cached = cosmic::task::future(async move {
            let list = cache
                .masked_emails(account_id.clone())
                .await
                .unwrap_or_else(|e| {
                    log::warn!("Reading cached masked addresses failed: {e}");
                    Vec::new()
                });
            Message::MaskedEmail(MaskedMsg::Cached(account_id, list))
        });
        Task::batch([cached, fetched])
    }

    pub(super) fn handle_masked_email(&mut self, msg: MaskedMsg) -> Task<Message> {
        match msg {
            MaskedMsg::Cached(account_id, list) => {
                let Some(idx) = self.account_index(&account_id) else {
                    return Task::none();
                };
                // The server's answer, if it came first, wins.
                let acct = &mut self.accounts[idx];
                if matches!(acct.masked, MaskedEmails::Unknown) && !list.is_empty() {
                    acct.masked = MaskedEmails::Known(list);
                }
                Task::none()
            }
            MaskedMsg::Fetched(account_id, read, result) => {
                let found = match result {
                    Ok(found) => found,
                    // The cached list, if any, stays; the next sync tries again.
                    Err(e) => {
                        log::warn!("Reading masked addresses failed: {e}");
                        return Task::none();
                    }
                };
                let Some(idx) = self.account_index(&account_id) else {
                    return Task::none();
                };
                let acct = &mut self.accounts[idx];
                // Sent before a change landed: the list as changed is newer
                // (#256). The next read brings the rest.
                if !acct.masked_reads.current(read) {
                    log::debug!("Dropping a masked list read from before a change");
                    return Task::none();
                }
                acct.masked = found;
                let (Some(cache), MaskedEmails::Known(list)) = (self.cache.clone(), &acct.masked)
                else {
                    return Task::none();
                };
                let list = list.clone();
                cosmic::task::future(async move {
                    if let Err(e) = cache.save_masked_emails(account_id, list).await {
                        log::warn!("Caching masked addresses failed: {e}");
                    }
                    Message::Noop
                })
            }
            MaskedMsg::Open(account_id, highlight) => {
                self.masked_dialog = Some(MaskedDialog {
                    account_id,
                    highlight,
                    confirm_delete: None,
                    changing: None,
                    error: None,
                    new_site: String::new(),
                    new_note: String::new(),
                    creating: Sending::No,
                    editing: None,
                });
                Task::none()
            }
            MaskedMsg::NewSiteChanged(v) => {
                if let Some(dialog) = self.masked_dialog.as_mut() {
                    dialog.new_site = v;
                }
                Task::none()
            }
            MaskedMsg::NewNoteChanged(v) => {
                if let Some(dialog) = self.masked_dialog.as_mut() {
                    dialog.new_note = v;
                }
                Task::none()
            }
            MaskedMsg::Create => self.create_masked_email(),
            MaskedMsg::Created {
                account_id,
                result,
                failure,
            } => self.masked_email_created(account_id, result, failure),
            MaskedMsg::Edit(id) => self.start_masked_edit(&id),
            MaskedMsg::EditSiteChanged(v) => self.type_masked_edit(|e| e.site = v),
            MaskedMsg::EditNoteChanged(v) => self.type_masked_edit(|e| e.note = v),
            MaskedMsg::SaveEdit => self.save_masked_edit(),
            MaskedMsg::CancelEdit => {
                if let Some(dialog) = self.masked_dialog.as_mut() {
                    dialog.editing = None;
                }
                Task::none()
            }
            MaskedMsg::Edited {
                account_id,
                id,
                result,
                failure,
            } => self.masked_email_edited(account_id, &id, result, failure),
            MaskedMsg::Copy(address) => {
                self.status_message = format!("Copied {address}");
                cosmic::iced::clipboard::write(address)
            }
            MaskedMsg::ConfirmDelete(id) => {
                if let Some(dialog) = self.masked_dialog.as_mut() {
                    dialog.confirm_delete = Some(id);
                }
                Task::none()
            }
            MaskedMsg::KeepIt => {
                if let Some(dialog) = self.masked_dialog.as_mut() {
                    dialog.confirm_delete = None;
                }
                Task::none()
            }
            MaskedMsg::SetState(id, state) => self.set_masked_state(id, state),
            MaskedMsg::Changed {
                account_id,
                id,
                state,
                result,
                failure,
            } => self.masked_state_changed(account_id, id, state, result, failure),
            MaskedMsg::SignInAgain(account_id) => {
                self.sign_in_again_for_masked_email(&account_id);
                Task::none()
            }
            MaskedMsg::Close => {
                self.masked_dialog = None;
                Task::none()
            }
        }
    }

    fn set_masked_state(&mut self, id: String, state: MaskedState) -> Task<Message> {
        let Some(dialog) = self.masked_dialog.as_mut() else {
            return Task::none();
        };
        if dialog.changing.is_some() {
            return Task::none();
        }
        dialog.confirm_delete = None;
        let account_id = dialog.account_id.clone();
        let Some(client) = self.client_for_account(&account_id) else {
            if let Some(dialog) = self.masked_dialog.as_mut() {
                dialog.error = Some("The account isn't connected".into());
            }
            return Task::none();
        };
        if let Some(dialog) = self.masked_dialog.as_mut() {
            dialog.changing = Some(id.clone());
            dialog.error = None;
        }
        cosmic::task::future(async move {
            let (result, failure) = match masked_email::set_state(&client, &id, state).await {
                Ok(()) => (Ok(()), None),
                Err(masked_email::MaskedEmailError::Server(e)) => {
                    let failure = Failure::from(e);
                    (Err(failure.to_string()), Some(failure))
                }
                Err(refused) => (Err(refused.to_string()), None),
            };
            Message::MaskedEmail(MaskedMsg::Changed {
                account_id,
                id,
                state,
                result,
                failure,
            })
        })
    }

    fn masked_state_changed(
        &mut self,
        account_id: String,
        id: String,
        state: MaskedState,
        result: Result<(), String>,
        failure: Option<Failure>,
    ) -> Task<Message> {
        if let Some(dialog) = self.masked_dialog.as_mut() {
            dialog.changing = None;
        }
        let Some(idx) = self.account_index(&account_id) else {
            return Task::none();
        };
        if let Err(why) = result {
            if let Some(dialog) = self.masked_dialog.as_mut() {
                dialog.error = Some(format!("Couldn't change it: {why}"));
            }
            return match failure {
                Some(failure) => self.handle_failure(idx, &failure, Doing::Action),
                None => Task::none(),
            };
        }
        // A read sent before this is stale (#256).
        self.accounts[idx].masked_reads.changed();
        let MaskedEmails::Known(list) = &mut self.accounts[idx].masked else {
            return Task::none();
        };
        let Some(m) = list.iter_mut().find(|m| m.id == id) else {
            return Task::none();
        };
        m.state = state;
        self.status_message = format!("{}: {}", m.email, state_label(state));
        let (Some(cache), list) = (self.cache.clone(), list.clone()) else {
            return Task::none();
        };
        cosmic::task::future(async move {
            if let Err(e) = cache.save_masked_emails(account_id, list).await {
                log::warn!("Caching masked addresses failed: {e}");
            }
            Message::Noop
        })
    }

    /// Core's re-authorization dialog for the account, captioned for Masked
    /// Email; once saved, the account connects again and its next folder
    /// sync reads Masked Email.
    fn sign_in_again_for_masked_email(&mut self, account_id: &str) {
        let Some(idx) = self.account_index(account_id) else {
            return;
        };
        let config = &self.accounts[idx].config;
        let mut model = SetupModel::from_config_needs(&ConfigNeedsInput::OAuthReauth {
            account_id: config.id.clone(),
            label: config.label.clone(),
            jmap_url: config.jmap_url.clone(),
            username: config.username.clone(),
            error: String::new(),
        });
        model.error = None;
        self.masked_dialog = None;
        self.setup_model = Some(model);
        self.reauth_reason = ReauthReason::MaskedEmail;
    }

    /// The dialog, while open.
    pub(super) fn masked_email_dialog(&self) -> Option<Element<'_, Message>> {
        let dialog = self.masked_dialog.as_ref()?;
        let acct = &self.accounts[self.account_index(&dialog.account_id)?];
        Some(crate::ui::masked_email::dialog(
            &acct.config.label,
            &acct.masked,
            dialog,
        ))
    }
}

mod create;
mod edit;

#[cfg(test)]
mod tests;
