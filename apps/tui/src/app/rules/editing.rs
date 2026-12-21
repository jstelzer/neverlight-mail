//! The panel in the app: opening it on the accounts connected here and their
//! folders, its keys, and saving. A save goes over the version last found
//! in the home account (a first save: the account picked with `a`); a save
//! another app beat is refused (core `SaveError::Changed`): the edit is
//! kept, the accounts are looked at again, and `u` shows theirs.

use crossterm::event::KeyEvent;
use neverlight_mail_core::account_identity::ServerIdentity;
use neverlight_mail_core::rights::Right;
use neverlight_mail_core::rules::{self, Found, RuleSet, Settled, Version};

use super::panel::{Choice, Editable, Outcome, PanelStep, RulesPanel};
use super::{RulesResult, without_rules_folder};
use crate::app::{App, AppEvent, BgResult};

/// The accounts and folders the panel offers.
pub type Choices = Vec<Choice>;

impl App {
    /// `S`: the rules as found, on every connected account's folders.
    pub(in crate::app) fn open_rules(&mut self) {
        let base = self
            .rules
            .looks
            .settled()
            .runs()
            .cloned()
            .unwrap_or_default();
        self.rules.panel = Some(RulesPanel::new(base));
        self.status = "Reading the accounts' folders…".into();
        self.look_for_rules_everywhere();
        let accounts: Vec<_> = self
            .accounts
            .iter()
            .filter_map(|a| {
                let client = a.client.clone()?;
                Some((
                    a.config.id.clone(),
                    a.config.label.clone(),
                    client,
                    a.folders.clone(),
                ))
            })
            .collect();
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let mut choices = Vec::new();
            for (account_id, label, client, mut folders) in accounts {
                // Another account's folders load only when it's switched to.
                if folders.is_empty() {
                    folders = cache
                        .load_folders(account_id.clone())
                        .await
                        .unwrap_or_default();
                }
                if folders.is_empty() {
                    folders =
                        neverlight_mail_core::sync::sync_mailboxes(&client, &cache, &account_id)
                            .await
                            .unwrap_or_default();
                }
                let folders = without_rules_folder(folders)
                    .into_iter()
                    .filter(|f| f.role.as_deref() != Some("inbox") && f.rights.may(Right::AddItems))
                    .map(|f| (f.mailbox_id, f.path))
                    .collect();
                choices.push(Choice {
                    account_id,
                    label,
                    identity: ServerIdentity::of_client(&client),
                    folders,
                });
            }
            let _ = tx.send(BgResult::Rules(RulesResult::Choices(choices)));
        });
    }

    pub(super) fn rules_choices(&mut self, choices: Choices) {
        let Some(panel) = self.rules.panel.as_mut() else {
            return;
        };
        if panel.step != PanelStep::Loading {
            return;
        }
        panel.choices = choices;
        panel.step = PanelStep::Editing;
        self.status.clear();
    }

    /// Whether what was found can be changed here: not while several
    /// accounts hold rules, nor a newer app's.
    pub(crate) fn rules_editable(&self) -> Editable {
        match self.rules.looks.settled() {
            Settled::Several(_) | Settled::Home(_, Found::Newer { .. }) => Editable::No,
            Settled::NoRules | Settled::Home(..) => Editable::Yes,
        }
    }

    /// A key while the panel is open.
    pub(in crate::app) fn handle_rules_key(&mut self, key: KeyEvent) -> AppEvent {
        let editable = self.rules_editable();
        let Some(panel) = self.rules.panel.as_mut() else {
            return AppEvent::Continue;
        };
        panel.error = None;
        match panel.key(key, editable) {
            Outcome::Nothing => {}
            Outcome::Close => {
                let edited = panel.edited();
                self.rules.panel = None;
                self.status = if edited {
                    "Sorting rules not saved".into()
                } else {
                    String::new()
                };
            }
            Outcome::Save => self.save_rules(),
        }
        AppEvent::Continue
    }

    /// The account a save goes to, and the version it replaces.
    fn rules_target(&self) -> Result<(String, Version), String> {
        let Some(panel) = &self.rules.panel else {
            return Err("The panel is closed".into());
        };
        let home = match self.rules.looks.settled() {
            Settled::Home(home, _) => home,
            Settled::NoRules => panel
                .choices
                .get(panel.new_home)
                .map(|c| c.account_id.clone())
                .ok_or("No account is connected to keep the rules in")?,
            Settled::Several(_) => return Err("More than one account holds sorting rules".into()),
        };
        let version = self
            .rules
            .looks
            .version_in(&home)
            .ok_or("Those rules were saved by a newer Neverlight Mail")?;
        Ok((home, version))
    }

    fn save_rules(&mut self) {
        let target = self.rules_target();
        let client = target.as_ref().ok().and_then(|(home, _)| {
            let idx = self.account_idx_by_id(home)?;
            self.accounts[idx].client.clone()
        });
        let Some(panel) = self.rules.panel.as_mut() else {
            return;
        };
        let (home, version) = match target {
            Ok(target) => target,
            Err(why) => {
                panel.error = Some(why);
                return;
            }
        };
        let Some(client) = client else {
            panel.error = Some("That account isn't connected".into());
            return;
        };
        let problems = rules::problem_lines(&panel.draft);
        if !problems.is_empty() {
            panel.error = Some("Fix the problems listed first".into());
            return;
        }
        panel.step = PanelStep::Saving;
        let set = panel.draft.clone();
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let result = rules::save(&client, &version, &set)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(BgResult::Rules(RulesResult::Saved {
                account_id: home,
                set,
                result,
            }));
        });
    }

    pub(super) fn rules_saved(
        &mut self,
        account_id: String,
        set: RuleSet,
        result: Result<Version, String>,
    ) {
        if self.account_idx_by_id(&account_id).is_none() {
            return;
        }
        match result {
            Ok(version) => {
                self.rules.looks.saved(account_id, set.clone(), version);
                if let Some(panel) = self.rules.panel.as_mut() {
                    panel.step = PanelStep::Editing;
                    panel.base = set;
                }
                self.status = "Sorting rules saved".into();
            }
            Err(why) => {
                if let Some(panel) = self.rules.panel.as_mut() {
                    panel.step = PanelStep::Editing;
                    panel.error = Some(format!("{why} (u shows what's there now)"));
                }
                // Another app may have saved first: show what's there now.
                self.look_for_rules_everywhere();
            }
        }
    }

    /// The accounts were looked at again: `u` goes back to what's there
    /// now, and a panel not yet edited shows it.
    pub(super) fn rules_found_again(&mut self) {
        let now = self
            .rules
            .looks
            .settled()
            .runs()
            .cloned()
            .unwrap_or_default();
        let Some(panel) = self.rules.panel.as_mut() else {
            return;
        };
        if !panel.edited() {
            panel.draft = now.clone();
            panel.keep_place();
        }
        panel.base = now;
    }
}
