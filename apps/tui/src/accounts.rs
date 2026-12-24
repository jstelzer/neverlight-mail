//! The TUI's own accounts (#377): it shares neither its config nor its
//! credentials with the desktop app, so it adds and removes its own
//! (`neverlight-mail-tui accounts`), and asks at start about each one that
//! can't sign in.

use neverlight_mail_core::config::{
    self, AccountConfig, Adopted, Client, ClientPrefs, ConfigNeedsInput, FileAccountConfig,
    MultiAccountFileConfig,
};
use neverlight_mail_core::drafts::{DraftSync, outbox};
use neverlight_mail_core::secrets::{self, Storage};
use neverlight_mail_core::store::CacheHandle;

use crate::setup::{self, SetupResult};
use crate::transfer::ask_line;
use crate::vault::{self, Without};

/// The first start with a config of its own: copy the accounts the TUI used
/// to share with the desktop app, and say so. The vault is open by now, if
/// there's one.
pub fn adopt() -> anyhow::Result<()> {
    let adopted = config::adopt_desktop_accounts()
        .map_err(|e| anyhow::anyhow!("Couldn't copy the accounts to the TUI's own config: {e}"))?;
    if let Adopted::Accounts(n) = adopted {
        eprintln!(
            "neverlight-mail-tui now keeps its accounts apart from the desktop app's. It has \
             copied {n} of them; from here on, add, sign in and remove accounts in each app."
        );
    }
    Ok(())
}

/// The accounts to start with. Asks about each one that can't sign in, or
/// sets up the first; `None` if that leaves none.
pub fn at_start() -> anyhow::Result<Option<Vec<AccountConfig>>> {
    let resolved = config::resolve_accounts();
    if resolved.accounts.is_empty() && resolved.needs_input.is_empty() {
        setup::run_setup(ConfigNeedsInput::FullSetup)?;
        return Ok(some_of(config::resolve_accounts().accounts));
    }
    if resolved.needs_input.is_empty() {
        return Ok(Some(resolved.accounts));
    }
    for needs in resolved.needs_input {
        let name = name_of(&needs);
        let go_on = format!("Going on without {name}.");
        if !yes(&ask_line(&format!(
            "{name} isn't signed in. Sign in now? [Y/n] "
        ))?) {
            eprintln!("{go_on}");
            continue;
        }
        if let SetupResult::Cancelled = setup::run_setup(needs)? {
            eprintln!("{go_on}");
        }
    }
    let accounts = some_of(config::resolve_accounts().accounts);
    if accounts.is_none() {
        eprintln!("No account is signed in.");
    }
    Ok(accounts)
}

fn some_of(accounts: Vec<AccountConfig>) -> Option<Vec<AccountConfig>> {
    (!accounts.is_empty()).then_some(accounts)
}

/// Enter alone is yes.
fn yes(answer: &str) -> bool {
    matches!(answer, "" | "y" | "Y" | "yes")
}

/// What the user calls the account `needs` is about.
fn name_of(needs: &ConfigNeedsInput) -> String {
    match needs {
        ConfigNeedsInput::FullSetup => "The account".into(),
        ConfigNeedsInput::OAuthReauth {
            label, username, ..
        } if !label.is_empty() && label != username => format!("{label} ({username})"),
        ConfigNeedsInput::OAuthReauth { username, .. }
        | ConfigNeedsInput::TokenOnly { username, .. } => username.clone(),
    }
}

/// `accounts`: one line for each, numbered as `accounts remove` takes them.
pub fn list() -> anyhow::Result<()> {
    adopt()?;
    let accounts = saved()?;
    if accounts.is_empty() {
        println!("No accounts. Add one: neverlight-mail-tui accounts add");
    }
    for (i, account) in accounts.iter().enumerate() {
        println!("{}. {}", i + 1, line(account));
    }
    Ok(())
}

fn line(account: &FileAccountConfig) -> String {
    format!(
        "{}  {}  {}",
        account.label, account.username, account.jmap_url
    )
}

/// `accounts add`: the setup form, as at the first start.
pub fn add() -> anyhow::Result<()> {
    if secrets::storage() == Storage::Memory {
        anyhow::bail!(
            "This host has no working keyring and no vault, so the sign-in would be lost when \
             this exits. Make a vault first: neverlight-mail-tui vault create"
        );
    }
    vault::open_at_start(Without::Stop)?;
    adopt()?;
    match setup::run_setup(ConfigNeedsInput::FullSetup)? {
        SetupResult::Cancelled => println!("No account added."),
        SetupResult::Configured { .. } => {
            println!(
                "Account added. A neverlight-mail-tui that's running shows it once restarted."
            );
        }
    }
    Ok(())
}

/// `accounts remove <number>`: the account's sign-in, mail and drafts here,
/// after saying what only exists here.
pub async fn remove(number: &str) -> anyhow::Result<()> {
    vault::open_at_start(Without::Stop)?;
    adopt()?;
    let accounts = saved()?;
    let account = pick(&accounts, number)?;
    // Before anything goes: what can't be opened can't be cleared either.
    let cache = CacheHandle::open("tui").map_err(|e| anyhow::anyhow!("{e}"))?;
    let only_here = OnlyHere::of(&cache, &account.id).await?;
    println!("{}", line(account));
    if let Some(warning) = only_here.warning() {
        println!("{warning}");
    }
    let answer = ask_line(
        "Remove it from neverlight-mail-tui, with its mail and drafts on this machine? The \
         server and other apps keep theirs. [y/N] ",
    )?;
    if !matches!(answer.as_str(), "y" | "Y" | "yes") {
        println!("Nothing removed.");
        return Ok(());
    }
    config::remove_account(&account.id).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut prefs = ClientPrefs::load(Client::Tui);
    if prefs.trusted_senders.remove(&account.id).is_some()
        && let Err(e) = prefs.save(Client::Tui)
    {
        eprintln!("Couldn't forget its trusted senders: {e}");
    }
    cache
        .remove_account(account.id.clone())
        .await
        .map_err(|e| anyhow::anyhow!("The account is removed, but its mail here isn't: {e}"))?;
    println!("Removed. Restart any neverlight-mail-tui that's running.");
    Ok(())
}

fn saved() -> anyhow::Result<Vec<FileAccountConfig>> {
    let config = MultiAccountFileConfig::load().map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(config.unwrap_or_default().accounts)
}

/// The account `number` names in `accounts`' list.
fn pick<'a>(
    accounts: &'a [FileAccountConfig],
    number: &str,
) -> anyhow::Result<&'a FileAccountConfig> {
    number
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| accounts.get(i))
        .ok_or_else(|| {
            anyhow::anyhow!("No account {number}; neverlight-mail-tui accounts lists them")
        })
}

/// What a removal loses for good.
struct OnlyHere {
    /// Drafts whose latest edit isn't on the server.
    drafts: usize,
    /// Messages in the outbox: waiting, or not sent.
    unsent: usize,
}

impl OnlyHere {
    async fn of(cache: &CacheHandle, account_id: &str) -> anyhow::Result<Self> {
        let unsent = outbox::list(cache, account_id).await?;
        let drafts = cache.list_drafts(account_id.to_string()).await?;
        let drafts = drafts
            .iter()
            .filter(|d| !matches!(d.sync, DraftSync::Synced { .. }))
            .filter(|d| !unsent.iter().any(|o| o.id == d.id))
            .count();
        Ok(Self {
            drafts,
            unsent: unsent.len(),
        })
    }

    fn warning(&self) -> Option<String> {
        let count = |n: usize, what: &str| match n {
            0 => None,
            1 => Some(format!("1 {what}")),
            n => Some(format!("{n} {what}s")),
        };
        let lost: Vec<String> = [
            count(self.unsent, "unsent message"),
            count(self.drafts, "draft"),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!lost.is_empty()).then(|| {
            format!(
                "Only on this machine, and lost with it: {}.",
                lost.join(" and ")
            )
        })
    }
}

#[cfg(test)]
#[path = "accounts_tests.rs"]
mod tests;
