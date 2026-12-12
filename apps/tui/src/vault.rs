//! The vault on a host with no keyring (#151, core `secrets`): opened at
//! start with its passphrase, made with `neverlight-mail-tui vault create`.

use std::io::{self, Write};

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal;

use neverlight_mail_core::secrets::{self, Storage, VaultError};

/// How many passphrases to try before going on without the vault.
const TRIES: usize = 3;

/// Before anything reads a credential: open the vault if there's one.
/// Without it (no passphrase given), credentials kept there can't be read
/// this run, and new ones stay in memory.
pub fn open_at_start() -> anyhow::Result<()> {
    if secrets::storage() != Storage::Vault {
        return Ok(());
    }
    for _ in 0..TRIES {
        let Some(passphrase) = ask("Vault passphrase (Enter to go on without it): ")? else {
            eprintln!("Going on without the vault: its sign-ins can't be used this run.");
            return Ok(());
        };
        match secrets::open_vault(passphrase) {
            Ok(()) => return Ok(()),
            Err(VaultError::WrongPassphrase) => eprintln!("That passphrase doesn't open it."),
            Err(VaultError::InUse) => anyhow::bail!(
                "Another neverlight-mail-tui has the vault open. Quit it first; to run \
                 two at once, give the second its own sign-in (a host of its own, or a \
                 config and vault of its own)"
            ),
            Err(e) => return Err(anyhow::anyhow!("{e}")),
        }
    }
    Err(anyhow::anyhow!("The vault didn't open after {TRIES} tries"))
}

/// `vault create`: a vault for a host whose keyring doesn't work.
pub fn create() -> anyhow::Result<()> {
    match secrets::storage() {
        Storage::Vault => anyhow::bail!("This host already has a vault"),
        Storage::Keyring => anyhow::bail!(
            "The keyring works on this host, so credentials go there; a vault would hold nothing"
        ),
        Storage::Memory => {}
    }
    println!(
        "Sign-ins will be kept in a file encrypted under this passphrase, and asked for at \
         each start. Forgotten, they're lost: sign in again."
    );
    let Some(first) = ask("New vault passphrase: ")? else {
        anyhow::bail!("No vault made: a passphrase is required");
    };
    let Some(again) = ask("Again: ")? else {
        anyhow::bail!("No vault made");
    };
    if first != again {
        anyhow::bail!("The passphrases differ; no vault made");
    }
    eprintln!("Making the vault...");
    secrets::create_vault(first).map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("Vault made. Start neverlight-mail-tui to sign in.");
    Ok(())
}

/// A line typed without echo; `None` for an empty one. Ctrl-C cancels.
fn ask(prompt: &str) -> anyhow::Result<Option<String>> {
    eprint!("{prompt}");
    io::stderr().flush()?;
    terminal::enable_raw_mode()?;
    let typed = read_hidden();
    terminal::disable_raw_mode()?;
    eprintln!();
    let typed = typed?;
    Ok((!typed.is_empty()).then_some(typed))
}

fn read_hidden() -> anyhow::Result<String> {
    let mut typed = String::new();
    loop {
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match key.code {
            KeyCode::Enter => return Ok(typed),
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                anyhow::bail!("Cancelled")
            }
            KeyCode::Backspace => {
                typed.pop();
            }
            KeyCode::Char(c) => typed.push(c),
            _ => {}
        }
    }
}
