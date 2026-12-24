//! Signing in a host with no browser from a desktop (#151; core
//! `setup::transfer`). On the host, `import-grant` shows a one-time key and
//! waits; on the desktop, `grant-for <session-url>` takes the key, signs in
//! in the browser for the host, and prints the grant sealed to that key; the
//! host opens it, renews it and saves the account. The desktop keeps nothing.

use std::io::{self, BufRead, Write};

use crossterm::event::{self, Event, KeyEventKind};
use crossterm::terminal;

use neverlight_mail_core::config::HistorySync;
use neverlight_mail_core::secrets::{self, Storage};
use neverlight_mail_core::setup::{
    self, AccountChoices, GrantReceiver, key_fingerprint, seal_grant,
};

use crate::vault::{self, Typed, Without};

const END: &str = "-----END AGE ENCRYPTED FILE-----";

/// The desktop's side: sign in for the host and seal the grant to its key.
pub fn grant_for(jmap_url: &str) -> anyhow::Result<()> {
    if !jmap_url.starts_with("https://") {
        anyhow::bail!("The session URL must be https://");
    }
    eprintln!("Paste the key `neverlight-mail-tui import-grant` shows on the host, then Enter:");
    let key = read_key()?;
    let fingerprint = key_fingerprint(&key)?;
    eprintln!("Key fingerprint: {fingerprint}");
    if !confirm("Is it the same as the host shows? [y/N] ")? {
        anyhow::bail!("Stopped: the key isn't the host's. Copy it again from import-grant");
    }
    // A sign-in of the host's own (its own registration and grant), never
    // stored here.
    let grant = crate::setup::browser_grant(jmap_url)?;
    let sealed = seal_grant(jmap_url, &grant, &key)?;
    drop(grant);
    eprintln!("\nPaste all of this into import-grant on the host:\n");
    println!("{sealed}");
    Ok(())
}

/// The host's side: show a key, take the sealed grant, renew it, save the
/// account.
pub async fn import_grant() -> anyhow::Result<()> {
    match secrets::storage() {
        Storage::Memory => anyhow::bail!(
            "This host has no working keyring and no vault, so the sign-in would be lost when \
             this exits. Make a vault first: neverlight-mail-tui vault create"
        ),
        Storage::Vault => vault::open_at_start(Without::Stop)?,
        Storage::Keyring => {}
    }
    crate::accounts::adopt()?;
    let receiver = GrantReceiver::new();
    println!("On your desktop, run: neverlight-mail-tui grant-for <session-url>");
    println!("and paste this key there:\n");
    for line in receiver.key().as_bytes().chunks(64) {
        println!("{}", String::from_utf8_lossy(line));
    }
    println!("\nKey fingerprint: {}", receiver.fingerprint());
    println!("\nThen paste the grant it prints here (Ctrl-C to stop; this key dies with it):");
    let blob = read_blob()?;
    let received = receiver.open(&blob)?;
    eprintln!("Renewing the grant at {}...", received.jmap_url());
    let sign_in = received.renew().await?;
    let verified = setup::verify(sign_in).await?;
    if verified.addresses.is_empty() {
        anyhow::bail!(
            "The server gave no address to send from; set this account up in the TUI instead"
        );
    }
    let username = verified.username.clone();
    let addresses = verified.addresses.clone();
    setup::save_new_account(
        verified,
        AccountChoices {
            label: String::new(),
            addresses,
            history_sync: HistorySync::Off,
        },
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("Signed in as {username}. Start neverlight-mail-tui.");
    Ok(())
}

/// The armored grant, from its BEGIN line to its END line.
fn read_blob() -> anyhow::Result<String> {
    let mut blob = String::new();
    for line in io::stdin().lock().lines() {
        let line = line?;
        if blob.is_empty() && !line.contains("BEGIN AGE ENCRYPTED FILE") {
            continue;
        }
        blob.push_str(line.trim());
        blob.push('\n');
        if line.contains(END) {
            return Ok(blob);
        }
    }
    anyhow::bail!("The grant ended before its END line")
}

/// The host's key, pasted. Raw mode: a terminal's line mode can take a
/// shorter line than the key (1024 bytes on macOS), and the host prints it
/// wrapped. Whitespace and line breaks are dropped; Enter ends it once
/// what's typed is a key.
fn read_key() -> anyhow::Result<String> {
    terminal::enable_raw_mode()?;
    let key = read_key_raw();
    terminal::disable_raw_mode()?;
    eprintln!();
    key
}

fn read_key_raw() -> anyhow::Result<String> {
    let mut key = String::new();
    loop {
        let Event::Key(press) = event::read()? else {
            continue;
        };
        if press.kind != KeyEventKind::Press {
            continue;
        }
        match vault::key_typed(press) {
            Typed::Cancel => anyhow::bail!("Cancelled"),
            Typed::Enter if key_fingerprint(&key).is_ok() => return Ok(key),
            Typed::Char(c) if !c.is_whitespace() => key.push(c),
            Typed::Enter | Typed::Char(_) | Typed::Backspace | Typed::Other => {}
        }
    }
}

fn confirm(prompt: &str) -> anyhow::Result<bool> {
    Ok(matches!(ask_line(prompt)?.as_str(), "y" | "Y" | "yes"))
}

/// A line typed at `prompt`, trimmed.
pub fn ask_line(prompt: &str) -> anyhow::Result<String> {
    eprint!("{prompt}");
    io::stderr().flush()?;
    let mut answer = String::new();
    if io::stdin().lock().read_line(&mut answer)? == 0 {
        anyhow::bail!("No answer: the input ended");
    }
    Ok(answer.trim().to_string())
}
