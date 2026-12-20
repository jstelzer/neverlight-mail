mod app;
mod compose;
mod setup;
mod terminal_id;
mod transfer;
mod ui;
mod vault;

use std::env;
use std::io::{self, Write};

use crossterm::ExecutableCommand;
use crossterm::event::{Event, EventStream, KeyEventKind, MouseEventKind};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use futures::StreamExt;
use ratatui::prelude::*;
use ratatui_image::picker::{Picker, ProtocolType};

use neverlight_mail_core::{config, mailto};

use app::{App, AppEvent, Passage};

/// RAII guard that restores the terminal on drop (including panics).
struct TermGuard;

impl Drop for TermGuard {
    fn drop(&mut self) {
        let _ = io::stdout().execute(crossterm::event::DisableMouseCapture);
        let _ = terminal::disable_raw_mode();
        let _ = io::stdout().execute(LeaveAlternateScreen);
    }
}

fn is_iterm2_like_terminal() -> bool {
    env::var("TERM_PROGRAM").is_ok_and(|v| v.contains("iTerm"))
        || env::var("LC_TERMINAL").is_ok_and(|v| v.contains("iTerm"))
}

fn detect_picker(terminal: Option<&str>) -> Picker {
    let mut picker = Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks());

    // In iTerm2 sessions, force iTerm2 protocol.
    // Some environments report kitty capabilities but don't correctly render
    // ratatui-image's kitty stateful path, resulting in an empty image pane.
    if is_iterm2_like_terminal() {
        picker.set_protocol_type(ProtocolType::Iterm2);
    }
    // A terminal that names itself as one that draws the picker's choice
    // wrong, wherever the environment doesn't say (ssh).
    if let Some(protocol) = terminal.and_then(terminal_id::image_protocol) {
        log::info!("terminal: {terminal:?}, images: {protocol:?}");
        picker.set_protocol_type(protocol);
    }

    picker
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    env_logger::init();

    let args: Vec<String> = env::args().skip(1).collect();
    let mut link = None;
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => {}
        ["vault", "create"] => return vault::create(),
        ["grant-for", url] => return transfer::grant_for(url),
        ["import-grant"] => return transfer::import_grant().await,
        // Compose with a mailto: link (#330), read before the terminal is
        // taken: one that's refused says why here.
        [url] if mailto::is_mailto(url) => match mailto::parse(url) {
            Ok(request) => link = Some(request),
            Err(why) => {
                eprintln!("neverlight-mail-tui: can't open the mail link: {why}");
                std::process::exit(2);
            }
        },
        _ => {
            eprintln!(
                "usage: neverlight-mail-tui [mailto:<link> | vault create | grant-for <session-url> | import-grant]"
            );
            std::process::exit(2);
        }
    }
    vault::open_at_start(vault::Without::GoOn)?;

    let accounts = match config::resolve_all_accounts() {
        Ok(accounts) if !accounts.is_empty() => accounts,
        Ok(_) => return Err(anyhow::anyhow!("No accounts configured")),
        Err(needs_input) => {
            match setup::run_setup(needs_input)? {
                setup::SetupResult::Cancelled => return Ok(()),
                setup::SetupResult::Configured { .. } => {}
            }
            config::resolve_all_accounts()
                .map_err(|e| anyhow::anyhow!("Config error after setup: {e:?}"))?
        }
    };

    let mut app = App::with_accounts(accounts).await?;
    if let Some(request) = link {
        app.open_mailto(request);
    }

    // Terminal setup
    terminal::enable_raw_mode()?;
    io::stdout().execute(EnterAlternateScreen)?;
    io::stdout().execute(crossterm::event::EnableMouseCapture)?;
    let _guard = TermGuard; // restores terminal on drop (including panics)

    // Detect terminal image protocol (sixel/kitty/iterm2/halfblocks).
    // Must happen AFTER alternate screen, BEFORE EventStream.
    // The terminal's name first: the picker's own query reads stdin too.
    let terminal = terminal_id::identify();
    app.set_picker(detect_picker(terminal.as_deref()));
    app.set_passage(Passage::detect(
        terminal.as_deref(),
        env::var_os("TMUX").is_some(),
    ));

    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;

    run(&mut terminal, &mut app).await
}

async fn run(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> anyhow::Result<()> {
    let mut reader = EventStream::new();

    loop {
        // A mail link waiting for compose to close (#330).
        app.deliver_pending_mailto();
        terminal.draw(|frame| ui::render(frame, app))?;
        let notices = app.take_notices();
        if !notices.is_empty() {
            let backend = terminal.backend_mut();
            backend.write_all(&notices)?;
            Write::flush(backend)?;
        }

        tokio::select! {
            // Input events — wake immediately on keypress
            maybe_event = reader.next() => {
                match maybe_event {
                    Some(Ok(Event::Key(key))) if key.kind == KeyEventKind::Press => {
                        match app.handle_key(key) {
                            AppEvent::Continue => {}
                            AppEvent::Quit => break,
                            AppEvent::SignInAgain(account_idx) => {
                                let config = &app.accounts[account_idx].config;
                                let (id, url) = (config.id.clone(), config.jmap_url.clone());
                                let result = setup::sign_in_again(terminal, &id, &url)?;
                                app.signed_in_again(account_idx, result);
                            }
                        }
                    }
                    Some(Ok(Event::Mouse(mouse))) => {
                        match mouse.kind {
                            MouseEventKind::Down(_)
                            | MouseEventKind::ScrollUp
                            | MouseEventKind::ScrollDown => {
                                app.handle_mouse(mouse.kind, mouse.column, mouse.row);
                            }
                            _ => continue, // skip redraw for move/drag noise
                        }
                    }
                    Some(Ok(Event::Resize(_, _))) => {
                        // Wake is enough — draw() at loop top picks up new size.
                    }
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
            // Background task results — JMAP fetches land here
            Some(result) = app.bg_rx.recv() => {
                app.apply(result);
            }
            // Image resize requests from ThreadProtocol
            Some(request) = app.img_resize_rx.recv() => {
                app.apply_image_resize(request);
            }
        }
    }
    Ok(())
}
