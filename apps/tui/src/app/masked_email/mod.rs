//! Masked Email (#177, core `masked_email`): Fastmail's per-site addresses.
//! Each account's list comes from the cache at once and from the server when
//! its folders load. A message sent to one says which site it was made for;
//! `M` lists them, the open message's first, to disable, enable or delete;
//! `n` there makes a new one (`create.rs`).

use crossterm::event::KeyCode;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::masked_email::{self, MaskedEmail, MaskedEmailAccess, MaskedState};
use neverlight_mail_core::policy::Doing;

use super::{App, AppEvent, BgResult};

/// The panel's keys, shown in its title.
pub const MASKED_KEYS: &str = "↑↓ · n new · d disable · e enable · x delete · Esc close";

/// The sign-in offer's keys.
pub const SIGN_IN_KEYS: &str = "Enter sign in with the browser · Esc close";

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
}

pub enum MaskedResult {
    /// The cached list, while the server's is fetched.
    Cached {
        account_idx: usize,
        list: Vec<MaskedEmail>,
    },
    Fetched {
        account_idx: usize,
        result: Result<MaskedEmails, Failure>,
    },
    Changed {
        account_idx: usize,
        id: String,
        state: MaskedState,
        result: Result<(), String>,
        failure: Option<Failure>,
    },
    Created {
        account_idx: usize,
        result: Result<MaskedEmail, String>,
        failure: Option<Failure>,
    },
}

/// What `M` shows: the list, or, for an account signed in before sign-ins
/// asked for Masked Email, the offer of a new sign-in.
pub enum MaskedPanel {
    List(MaskedList),
    SignInOffer {
        account_idx: usize,
        /// Why the last sign-in from here failed.
        failed: Option<String>,
    },
}

impl MaskedPanel {
    pub fn account_idx(&self) -> usize {
        match self {
            MaskedPanel::List(list) => list.account_idx,
            MaskedPanel::SignInOffer { account_idx, .. } => *account_idx,
        }
    }
}

/// The open list.
pub struct MaskedList {
    pub account_idx: usize,
    /// The selected address's id.
    pub selected: Option<String>,
    /// `x` once: the address waiting for a second `x` to be deleted.
    pub confirm_delete: Option<String>,
    /// The address whose change is being sent.
    pub changing: Option<String>,
    /// `n`: the new address being typed.
    pub new: Option<create::NewForm>,
}

/// The panel's order: what still receives mail first, then disabled, then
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

/// What a state means for its mail, for the panel and the status line.
pub fn state_label(state: MaskedState) -> &'static str {
    match state {
        MaskedState::Pending => "new",
        MaskedState::Enabled => "on",
        MaskedState::Disabled => "off: mail to Trash",
        MaskedState::Deleted => "deleted: mail bounces",
    }
}

/// The line a message to a masked address gets under its date.
pub fn sent_to_line(masked: &MaskedEmail) -> String {
    let site = masked.site().unwrap_or("no site given");
    format!(
        "To: your masked address for {site} ({}; M)",
        state_label(masked.state)
    )
}

/// What a key in the panel does.
#[derive(Debug, PartialEq, Eq)]
enum Decision {
    Close,
    Select(String),
    /// `n`: type a new address.
    New,
    /// `x` once: ask before deleting.
    Confirm {
        id: String,
        email: String,
    },
    Already {
        email: String,
        state: MaskedState,
    },
    Change {
        id: String,
        email: String,
        state: MaskedState,
    },
    Nothing,
}

/// `code` in the panel showing `rows`, with `selected` highlighted and
/// `confirming` waiting for a second `x`. Any other key cancels a delete.
fn decide(
    code: KeyCode,
    rows: &[&MaskedEmail],
    selected: Option<&str>,
    confirming: Option<&str>,
) -> Decision {
    let at = selected
        .and_then(|id| rows.iter().position(|m| m.id == id))
        .unwrap_or(0);
    let select = |i: usize| {
        rows.get(i)
            .map_or(Decision::Nothing, |m| Decision::Select(m.id.clone()))
    };
    let state = match code {
        KeyCode::Esc | KeyCode::Char('q') => return Decision::Close,
        KeyCode::Down | KeyCode::Char('j') => {
            return select((at + 1).min(rows.len().saturating_sub(1)));
        }
        KeyCode::Up | KeyCode::Char('k') => return select(at.saturating_sub(1)),
        KeyCode::Char('n') => return Decision::New,
        KeyCode::Char('d') => MaskedState::Disabled,
        KeyCode::Char('e') => MaskedState::Enabled,
        KeyCode::Char('x') => MaskedState::Deleted,
        _ => return Decision::Nothing,
    };
    let Some(m) = rows.get(at) else {
        return Decision::Nothing;
    };
    let (id, email) = (m.id.clone(), m.email.clone());
    if m.state == state {
        return Decision::Already { email, state };
    }
    if state == MaskedState::Deleted && confirming != Some(m.id.as_str()) {
        return Decision::Confirm { id, email };
    }
    Decision::Change { id, email, state }
}

impl App {
    /// After an account's folders load: its cached list now, the server's
    /// when it comes.
    pub(super) fn spawn_check_masked_email(&self, account_idx: usize) {
        let acct = &self.accounts[account_idx];
        let Some(client) = acct.client.clone() else {
            return;
        };
        let auth = acct.config.auth.clone();
        let account_id = acct.config.id.clone();
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let access = masked_email::access(&auth, &client);
            if access == MaskedEmailAccess::Offered {
                match cache.masked_emails(account_id.clone()).await {
                    Ok(list) if !list.is_empty() => {
                        let _ = tx.send(BgResult::MaskedEmail(MaskedResult::Cached {
                            account_idx,
                            list,
                        }));
                    }
                    Ok(_) => {}
                    Err(e) => log::warn!("Reading cached masked addresses failed: {e}"),
                }
            }
            let result = match access {
                MaskedEmailAccess::NotOffered => Ok(MaskedEmails::NotOffered),
                MaskedEmailAccess::SignInAgain => Ok(MaskedEmails::SignInAgain),
                MaskedEmailAccess::Offered => match masked_email::list(&client).await {
                    Ok(Some(list)) => {
                        if let Err(e) = cache.save_masked_emails(account_id, list.clone()).await {
                            log::warn!("Caching masked addresses failed: {e}");
                        }
                        Ok(MaskedEmails::Known(list))
                    }
                    // The session changed since `access` read it.
                    Ok(None) => Ok(MaskedEmails::NotOffered),
                    Err(e) => Err(Failure::from(e)),
                },
            };
            let _ = tx.send(BgResult::MaskedEmail(MaskedResult::Fetched {
                account_idx,
                result,
            }));
        });
    }

    /// `M`: the active account's masked addresses, the open message's first.
    pub(super) fn open_masked_emails(&mut self) {
        let account_idx = self.active_account;
        let acct = self.active();
        let label = acct.config.label.clone();
        match &acct.masked {
            MaskedEmails::Unknown => {
                self.status = format!("{label}: masked addresses not read yet");
            }
            MaskedEmails::NotOffered => {
                self.status = format!(
                    "{label} has no Masked Email (its server, or its sign-in, doesn't offer it)"
                );
            }
            MaskedEmails::SignInAgain => {
                self.masked_panel = Some(MaskedPanel::SignInOffer {
                    account_idx,
                    failed: None,
                });
                self.status = SIGN_IN_KEYS.into();
            }
            MaskedEmails::Known(list) => {
                let selected = self
                    .open_message_masked(list)
                    .or_else(|| rows(list).first().map(|m| m.id.clone()));
                self.masked_panel = Some(MaskedPanel::List(MaskedList {
                    account_idx,
                    selected,
                    confirm_delete: None,
                    changing: None,
                    new: None,
                }));
                self.status = MASKED_KEYS.into();
            }
        }
    }

    /// The masked address the open conversation's first message to one
    /// reached.
    fn open_message_masked(&self, list: &[MaskedEmail]) -> Option<String> {
        self.conversation.iter().find_map(|email| {
            let m = &email.summary;
            masked_email::sent_to(list, &m.to, &m.cc).map(|found| found.id.clone())
        })
    }

    /// A key while the panel is open.
    pub(super) fn handle_masked_key(&mut self, code: KeyCode) -> AppEvent {
        let panel = match self.masked_panel.as_mut() {
            None => return AppEvent::Continue,
            Some(MaskedPanel::SignInOffer { account_idx, .. }) => {
                let account_idx = *account_idx;
                match code {
                    KeyCode::Enter => return AppEvent::SignInAgain(account_idx),
                    KeyCode::Esc | KeyCode::Char('q') => {
                        self.masked_panel = None;
                        self.status.clear();
                    }
                    _ => {}
                }
                return AppEvent::Continue;
            }
            Some(MaskedPanel::List(panel)) if panel.new.is_some() => {
                return self.handle_new_masked_key(code);
            }
            Some(MaskedPanel::List(panel)) => panel,
        };
        let list = self.accounts[panel.account_idx].masked.list();
        let confirming = panel.confirm_delete.take();
        match decide(
            code,
            &rows(list),
            panel.selected.as_deref(),
            confirming.as_deref(),
        ) {
            Decision::Close => {
                self.masked_panel = None;
                self.status.clear();
            }
            Decision::Select(id) => {
                panel.selected = Some(id);
                self.status = MASKED_KEYS.into();
            }
            Decision::New => {
                panel.new = Some(create::NewForm::default());
                self.status = create::NEW_KEYS.into();
            }
            Decision::Confirm { id, email } => {
                panel.confirm_delete = Some(id);
                self.status =
                    format!("Delete {email}? Its mail will bounce. Press x again to delete");
            }
            Decision::Already { email, state } => {
                self.status = format!("{email} is already {}", state_label(state));
            }
            Decision::Change { id, email, state } => {
                self.spawn_set_masked_state(id, email, state);
            }
            Decision::Nothing => self.status = MASKED_KEYS.into(),
        }
        AppEvent::Continue
    }

    fn spawn_set_masked_state(&mut self, id: String, email: String, state: MaskedState) {
        let Some(MaskedPanel::List(panel)) = self.masked_panel.as_mut() else {
            return;
        };
        if panel.changing.is_some() {
            self.status = "Still saving the last change".into();
            return;
        }
        let account_idx = panel.account_idx;
        let Some(client) = self.accounts[account_idx].client.clone() else {
            self.status = format!(
                "{} isn't connected",
                self.accounts[account_idx].config.label
            );
            return;
        };
        panel.changing = Some(id.clone());
        self.status = format!("Saving {email}…");
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let (result, failure) = match masked_email::set_state(&client, &id, state).await {
                Ok(()) => (Ok(()), None),
                Err(masked_email::MaskedEmailError::Server(e)) => {
                    let failure = Failure::from(e);
                    (Err(failure.to_string()), Some(failure))
                }
                Err(refused) => (Err(refused.to_string()), None),
            };
            let _ = tx.send(BgResult::MaskedEmail(MaskedResult::Changed {
                account_idx,
                id,
                state,
                result,
                failure,
            }));
        });
    }

    pub(super) fn apply_masked_email(&mut self, result: MaskedResult) {
        match result {
            MaskedResult::Cached { account_idx, list } => {
                let Some(acct) = self.accounts.get_mut(account_idx) else {
                    return;
                };
                // The server's answer, if it came first, wins.
                if matches!(acct.masked, MaskedEmails::Unknown) {
                    acct.masked = MaskedEmails::Known(list);
                }
            }
            MaskedResult::Fetched {
                account_idx,
                result,
            } => match result {
                Ok(found) => {
                    if let Some(acct) = self.accounts.get_mut(account_idx) {
                        acct.masked = found;
                    }
                }
                // The cached list, if any, stays; the next load tries again.
                Err(e) => log::warn!("Reading masked addresses failed: {e}"),
            },
            MaskedResult::Changed {
                account_idx,
                id,
                state,
                result,
                failure,
            } => {
                if let Some(MaskedPanel::List(panel)) = self.masked_panel.as_mut() {
                    panel.changing = None;
                }
                match result {
                    Ok(()) => self.note_masked_state(account_idx, &id, state),
                    Err(why) => {
                        self.status = format!("Couldn't change the masked address: {why}");
                        if let Some(failure) = failure {
                            self.handle_failure(account_idx, &failure, Doing::Action);
                        }
                    }
                }
            }
            MaskedResult::Created {
                account_idx,
                result,
                failure,
            } => self.masked_email_created(account_idx, result, failure),
        }
    }

    /// A change the server took: shown at once, and cached.
    fn note_masked_state(&mut self, account_idx: usize, id: &str, state: MaskedState) {
        let Some(acct) = self.accounts.get_mut(account_idx) else {
            return;
        };
        let MaskedEmails::Known(list) = &mut acct.masked else {
            return;
        };
        let Some(m) = list.iter_mut().find(|m| m.id == id) else {
            return;
        };
        m.state = state;
        self.status = format!("{}: {}", m.email, state_label(state));
        self.cache_masked_emails(account_idx);
    }

    /// Save the account's list, as the app has it, to the cache.
    fn cache_masked_emails(&self, account_idx: usize) {
        let Some(acct) = self.accounts.get(account_idx) else {
            return;
        };
        let MaskedEmails::Known(list) = &acct.masked else {
            return;
        };
        let (cache, account_id, list) = (self.cache.clone(), acct.config.id.clone(), list.clone());
        tokio::spawn(async move {
            if let Err(e) = cache.save_masked_emails(account_id, list).await {
                log::warn!("Caching masked addresses failed: {e}");
            }
        });
    }
}

mod create;
mod sign_in;
pub use create::{NEW_KEYS, NewField, NewForm, Sending};

#[cfg(test)]
mod tests;
