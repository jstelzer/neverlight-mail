//! The vault on a host with no keyring (#151, core `secrets`): opened at
//! start with its passphrase, made with `neverlight-mail-tui vault create`.

use std::io::{self, Write};

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::terminal;

use neverlight_mail_core::secrets::{self, MIN_PASSPHRASE, Storage, VaultError};

/// How many passphrases to try before going on without the vault.
const TRIES: usize = 3;

/// What an empty passphrase means.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Without {
    /// Go on without the vault (the TUI: its sign-ins can't be read this
    /// run, and new ones stay in memory).
    GoOn,
    /// Stop: what this run stores must last (import-grant).
    Stop,
}

/// Before anything reads or stores a credential: open the vault if there's
/// one.
pub fn open_at_start(without: Without) -> anyhow::Result<()> {
    if secrets::storage() != Storage::Vault {
        return Ok(());
    }
    let prompt = match without {
        Without::GoOn => "Vault passphrase (Enter to go on without it): ",
        Without::Stop => "Vault passphrase: ",
    };
    for _ in 0..TRIES {
        let Some(passphrase) = ask(prompt)? else {
            if without == Without::Stop {
                anyhow::bail!("The vault is needed to keep the sign-in");
            }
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
    crate::accounts::adopt()?;
    println!(
        "Sign-ins will be kept in a file encrypted under this passphrase, and asked for at \
         each start. Forgotten, they're lost: sign in again."
    );
    for _ in 0..TRIES {
        let Some(passphrase) = new_passphrase()? else {
            continue;
        };
        eprintln!("Making the vault...");
        secrets::create_vault(passphrase).map_err(|e| anyhow::anyhow!("{e}"))?;
        println!("Vault made. Start neverlight-mail-tui to sign in.");
        return Ok(());
    }
    anyhow::bail!("No vault made")
}

/// A new passphrase, typed twice; `None` (after saying why) if it won't do.
fn new_passphrase() -> anyhow::Result<Option<String>> {
    let first = ask(&format!(
        "New vault passphrase (at least {MIN_PASSPHRASE} characters): "
    ))?
    .unwrap_or_default();
    if let Err(e) = secrets::check_passphrase(&first) {
        eprintln!("{e}.");
        return Ok(None);
    }
    let again = ask("Again: ")?.unwrap_or_default();
    if first != again {
        eprintln!("The passphrases differ.");
        return Ok(None);
    }
    Ok(Some(first))
}

/// A line typed without echo; `None` for an empty one. Ctrl-C cancels.
pub fn ask(prompt: &str) -> anyhow::Result<Option<String>> {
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
        match key_typed(key) {
            Typed::Enter => return Ok(typed),
            Typed::Cancel => anyhow::bail!("Cancelled"),
            Typed::Backspace => {
                typed.pop();
            }
            Typed::Char(c) => typed.push(c),
            Typed::Other => {}
        }
    }
}

/// A key pressed at a prompt read in raw mode.
pub enum Typed {
    Enter,
    Cancel,
    Backspace,
    Char(char),
    /// Anything else, a control key included: never part of what's typed.
    Other,
}

/// In raw mode a line feed arrives as Ctrl-J, not Enter (a terminal sends
/// a carriage return for Enter, but some paste a line break as a line
/// feed), so both end the line.
pub fn key_typed(key: KeyEvent) -> Typed {
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Enter => Typed::Enter,
        KeyCode::Char('j') if control => Typed::Enter,
        KeyCode::Char('c') if control => Typed::Cancel,
        KeyCode::Backspace => Typed::Backspace,
        KeyCode::Char(_) if control => Typed::Other,
        KeyCode::Char(c) => Typed::Char(c),
        _ => Typed::Other,
    }
}
