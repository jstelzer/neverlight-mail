use std::io;

use crossterm::ExecutableCommand;
use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use neverlight_mail_core::config::ConfigNeedsInput;
use neverlight_mail_core::setup::{
    self, FieldId, OAuthGrant, SetupInput, SetupModel, SetupRequest, SetupStep, SetupTransition,
    VerifiedReauth, VerifyError,
};
use neverlight_mail_oauth::{AppInfo, OAuthRedirectHandler};

use crate::transfer::ask_line;

pub use neverlight_mail_core::setup::SetupOutcome as SetupResult;

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

pub fn run_setup(needs: ConfigNeedsInput) -> anyhow::Result<SetupResult> {
    let mut model = SetupModel::from_config_needs(&needs);

    terminal::enable_raw_mode()?;
    io::stdout().execute(EnterAlternateScreen)?;

    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;

    let result = run_form(&mut terminal, &mut model);

    io::stdout().execute(LeaveAlternateScreen)?;
    terminal::disable_raw_mode()?;

    result
}

// ---------------------------------------------------------------------------
// Blocking event loop — maps crossterm keys to SetupInput
// ---------------------------------------------------------------------------

fn run_form(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    model: &mut SetupModel,
) -> anyhow::Result<SetupResult> {
    // Re-authorizing: straight to the browser.
    if model.is_reauth()
        && let Some(outcome) = sign_in_with_browser(terminal, model)?
    {
        return Ok(outcome);
    }

    loop {
        terminal.draw(|frame| render(frame, model))?;

        let Event::Key(key) = event::read()? else {
            continue;
        };
        let ctrl_o =
            key.code == KeyCode::Char('o') && key.modifiers.contains(KeyModifiers::CONTROL);
        // Enter signs in with the browser unless a token was typed.
        let no_token = matches!(model.request, SetupRequest::Full)
            && matches!(model.step, SetupStep::SignIn)
            && model.username.is_empty()
            && model.token.is_empty();
        let asking = model.question().is_some();
        let by_browser = ctrl_o || (key.code == KeyCode::Enter && (model.is_reauth() || no_token));
        if by_browser && !asking {
            if let Some(outcome) = sign_in_with_browser(terminal, model)? {
                return Ok(outcome);
            }
            continue;
        }

        let confirming = matches!(
            model.step,
            SetupStep::Confirm(_) | SetupStep::ConfirmReauth(_)
        );
        let input = match key.code {
            // Esc goes back a step; from the first it quits.
            KeyCode::Esc if confirming => SetupInput::Back,
            KeyCode::Esc => SetupInput::Cancel,
            KeyCode::Enter => SetupInput::Submit,
            KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => SetupInput::PrevField,
            KeyCode::Tab => SetupInput::NextField,
            KeyCode::BackTab => SetupInput::PrevField,
            KeyCode::Char(c) => SetupInput::InsertChar(c),
            KeyCode::Backspace => SetupInput::Backspace,
            _ => continue,
        };
        let transition = model.update(input);
        if let Some(outcome) = follow(terminal, model, transition)? {
            return Ok(outcome);
        }
    }
}

/// Act on what the model asked for: sign in (core `setup::verify`) and give
/// it the answer, until it waits for input again or is done.
fn follow(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    model: &mut SetupModel,
    mut transition: SetupTransition,
) -> anyhow::Result<Option<SetupResult>> {
    loop {
        match transition {
            SetupTransition::Continue => return Ok(None),
            SetupTransition::Finished(outcome) => return Ok(Some(outcome)),
            SetupTransition::Verify(sign_in) => {
                terminal.draw(|frame| render(frame, model))?;
                // We're inside #[tokio::main]: run it on this runtime.
                let handle = tokio::runtime::Handle::current();
                let result =
                    tokio::task::block_in_place(|| handle.block_on(setup::verify(sign_in)));
                transition = model.update(SetupInput::Verified(result));
            }
            SetupTransition::VerifyReauth { account_id, grant } => {
                terminal.draw(|frame| render(frame, model))?;
                let result = verify_reauth(&account_id, grant);
                transition = model.update(SetupInput::ReauthVerified(result));
            }
        }
    }
}

/// Core's `verify_reauth`, run on this runtime (we're inside #[tokio::main]).
fn verify_reauth(account_id: &str, grant: OAuthGrant) -> Result<VerifiedReauth, VerifyError> {
    let handle = tokio::runtime::Handle::current();
    tokio::task::block_in_place(|| handle.block_on(setup::verify_reauth(account_id, grant)))
}

/// Sign in through the browser, then hand the grant to the model: a new
/// account signs in with it, a re-authorization is checked and saved. A failed sign-in
/// shows on the form.
fn sign_in_with_browser(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    model: &mut SetupModel,
) -> anyhow::Result<Option<SetupResult>> {
    let jmap_url = model.jmap_url.trim().to_string();
    if !jmap_url.starts_with("https://") {
        model.error = Some("JMAP URL required for browser sign-in".into());
        return Ok(None);
    }
    // Leave the alternate screen so the browser prompt is visible.
    io::stdout().execute(LeaveAlternateScreen)?;
    terminal::disable_raw_mode()?;
    let grant = browser_grant(&jmap_url);
    io::stdout().execute(EnterAlternateScreen)?;
    terminal::enable_raw_mode()?;
    terminal.clear()?;
    match grant {
        Ok(grant) => {
            let transition = model.update(SetupInput::OAuthSignedIn(grant));
            follow(terminal, model, transition)
        }
        Err(e) => {
            model.error = Some(format!("Browser sign-in failed: {e}"));
            Ok(None)
        }
    }
}

/// From inside the running TUI (#177): leave its screen, sign `account_id`
/// in again with the browser, check that it opens the account's own mailbox,
/// save the grant (core `save_reauth`: the
/// refresh token to the keyring, else memory; the granted scope to the
/// config), and come back.
pub(crate) fn sign_in_again(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    account_id: &str,
    jmap_url: &str,
) -> anyhow::Result<Result<OAuthGrant, String>> {
    io::stdout().execute(crossterm::event::DisableMouseCapture)?;
    io::stdout().execute(LeaveAlternateScreen)?;
    terminal::disable_raw_mode()?;
    let result = browser_grant(jmap_url)
        .map_err(|e| e.to_string())
        .and_then(|grant| {
            let mut reauth = verify_reauth(account_id, grant.clone()).map_err(|e| e.to_string())?;
            if let Some(question) = reauth.question() {
                let answer = ask_line(&format!("{question} [y/N] ")).map_err(|e| e.to_string())?;
                if !matches!(answer.as_str(), "y" | "Y" | "yes") {
                    return Err("Nothing changed: that isn't this account's mailbox".into());
                }
                reauth = reauth.confirmed();
            }
            setup::save_reauth(reauth).map(|()| grant)
        });
    terminal::enable_raw_mode()?;
    io::stdout().execute(EnterAlternateScreen)?;
    io::stdout().execute(crossterm::event::EnableMouseCapture)?;
    terminal.clear()?;
    Ok(result)
}

/// The OAuth flow: discover, register, open the browser, exchange the code.
pub(crate) fn browser_grant(jmap_url: &str) -> anyhow::Result<OAuthGrant> {
    eprintln!("Starting browser sign-in for {jmap_url}...");
    let handle = tokio::runtime::Handle::current();
    tokio::task::block_in_place(|| {
        handle.block_on(async {
            let redirect = neverlight_mail_oauth::LocalServerRedirect::bind("Neverlight Mail TUI")
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            let app_info = AppInfo {
                client_name: "Neverlight Mail TUI".into(),
                client_uri: "https://neverlight.com".into(),
                software_id: "neverlight-mail-tui".into(),
                software_version: env!("CARGO_PKG_VERSION").into(),
                redirect_uri: redirect.redirect_uri(),
            };
            let flow = neverlight_mail_oauth::OAuthFlow::discover_and_register(
                jmap_url,
                &app_info,
                neverlight_mail_core::session::SIGN_IN_SCOPES,
            )
            .await
            .map_err(|e| anyhow::anyhow!("Discovery failed: {e}"))?;

            eprintln!("Opening browser for authorization...");
            redirect
                .open_browser(&flow.authorization_url())
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            eprintln!("Waiting for authorization (complete the flow in your browser)...");
            let token_set = flow
                .authorize(&redirect)
                .await
                .map_err(|e| anyhow::anyhow!("Authorization failed: {e}"))?;
            let refresh_token = token_set
                .refresh_token
                .ok_or_else(|| anyhow::anyhow!("The server did not return a refresh token"))?;
            Ok(OAuthGrant {
                issuer: flow.issuer().to_string(),
                client_id: flow.client_id().to_string(),
                resource: flow.resource().to_string(),
                token_endpoint: flow.token_endpoint().to_string(),
                access_token: token_set.access_token,
                refresh_token,
                scope: token_set.scope,
            })
        })
    })
}

// ---------------------------------------------------------------------------
// Render — reads SetupModel fields, zero logic
// ---------------------------------------------------------------------------

fn render(frame: &mut Frame, model: &SetupModel) {
    let area = frame.area();
    let is_reauth = model.is_reauth();
    let dialog_w = 64u16.min(area.width.saturating_sub(4));
    let dialog_h = 20u16.min(area.height.saturating_sub(2));
    let x = (area.width.saturating_sub(dialog_w)) / 2;
    let y = (area.height.saturating_sub(dialog_h)) / 2;
    let dialog = Rect::new(x, y, dialog_w, dialog_h);

    frame.render_widget(Clear, dialog);
    let block = Block::default()
        .title(format!(" {} ", model.title()))
        .borders(Borders::ALL);
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);

    let dim = Style::default().fg(Color::DarkGray);
    let mut lines: Vec<Line> = vec![Line::from("")];
    let field_w = inner.width.saturating_sub(16) as usize;
    let new_account = matches!(model.request, SetupRequest::Full);

    let help = if let Some(question) = model.question() {
        lines.push(Line::from(question));
        "  Enter: yes, this account's  Esc: no"
    } else if is_reauth {
        lines.push(Line::from(format!("  Account:  {}", model.label)));
        lines.push(Line::styled(format!("  Server:   {}", model.jmap_url), dim));
        lines.push(Line::styled(format!("  Username: {}", model.username), dim));
        lines.push(Line::from(""));
        lines.push(Line::styled(
            "  Authorization expired. Press Enter to sign in again.",
            Style::default().fg(Color::Yellow),
        ));
        "  Enter: sign in with browser  Esc: quit"
    } else {
        match (&model.step, new_account) {
            (SetupStep::Confirm(verified), true) => {
                lines.push(Line::styled(
                    format!("  Signed in as {}", verified.username),
                    Style::default().fg(Color::Green),
                ));
                lines.push(Line::styled(
                    "  Check the name and the address you send as.",
                    dim,
                ));
                lines.push(Line::from(""));
                render_text_field(&mut lines, model, FieldId::Label, "       Label", field_w);
                render_text_field(&mut lines, model, FieldId::Email, "        From", field_w);
                lines.push(Line::styled(
                    "                From: several, comma-separated; the first is the default",
                    dim,
                ));
                "  Tab: next  Enter: save  Esc: back"
            }
            (step, true) => {
                lines.push(Line::styled(
                    "  Enter signs in with your browser; or type a username and token.",
                    dim,
                ));
                lines.push(Line::from(""));
                for (field, label) in [
                    (FieldId::JmapUrl, "    JMAP URL"),
                    (FieldId::Username, "    Username"),
                    (FieldId::Token, "       Token"),
                ] {
                    render_text_field(&mut lines, model, field, label, field_w);
                }
                if let SetupStep::Verifying = step {
                    lines.push(Line::from(""));
                    lines.push(Line::styled(
                        "  Signing in…",
                        Style::default().fg(Color::Yellow),
                    ));
                }
                "  Tab: next  Enter: sign in  Ctrl+O: browser  Esc: quit"
            }
            (_, false) => {
                for (field, label) in [
                    (FieldId::Label, "       Label"),
                    (FieldId::JmapUrl, "    JMAP URL"),
                    (FieldId::Username, "    Username"),
                    (FieldId::Token, "       Token"),
                    (FieldId::Email, "        From"),
                ] {
                    render_text_field(&mut lines, model, field, label, field_w);
                }
                "  Tab: next  Enter: save  Esc: quit"
            }
        }
    };

    lines.push(Line::from(""));
    if let Some(ref err) = model.error {
        lines.push(Line::styled(
            format!("  {err}"),
            Style::default().fg(Color::Red),
        ));
        lines.push(Line::from(""));
    }
    lines.push(Line::styled(help, dim));

    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

// ---------------------------------------------------------------------------
// Render helpers
// ---------------------------------------------------------------------------

fn render_text_field<'a>(
    lines: &mut Vec<Line<'a>>,
    model: &SetupModel,
    field: FieldId,
    label: &'a str,
    field_w: usize,
) {
    let active = model.active_field == field;
    let readonly = model.is_readonly(field);
    let value = model.field_value(field);

    let display_val = if field.is_secret() {
        "*".repeat(value.len())
    } else {
        value.to_string()
    };

    let mut rendered = if active && !readonly {
        format!("{}_", display_val)
    } else {
        display_val
    };
    rendered.truncate(field_w);

    let label_style = if readonly {
        Style::default().fg(Color::DarkGray)
    } else {
        Style::default()
    };
    let value_style = if active && !readonly {
        Style::default().fg(Color::Yellow)
    } else if readonly {
        Style::default().fg(Color::DarkGray)
    } else {
        Style::default()
    };

    lines.push(Line::from(vec![
        Span::styled(format!("  {}: ", label), label_style),
        Span::styled(rendered, value_style),
    ]));
}
