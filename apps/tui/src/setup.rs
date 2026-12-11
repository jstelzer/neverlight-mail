use std::io;

use crossterm::ExecutableCommand;
use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

use neverlight_mail_core::account_identity::{NewAccount, ServerIdentity, ensure_new};
use neverlight_mail_core::config::{
    AccountCapabilities, AuthBackend, ConfigNeedsInput, FileAccountConfig, HistorySync,
    MultiAccountFileConfig, new_account_id,
};
use neverlight_mail_core::setup::{
    FieldId, SetupInput, SetupModel, SetupTransition, parse_email_list,
};
use neverlight_mail_oauth::{AppInfo, OAuthRedirectHandler};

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
    let mut oauth_status: Option<String> = None;

    // For reauth, jump straight to the OAuth flow
    if model.is_reauth() {
        let jmap_url = model.jmap_url.trim().to_string();
        match run_oauth_flow(terminal, model, &jmap_url) {
            Ok(()) => return Ok(SetupResult::Configured),
            Err(e) => {
                io::stdout().execute(EnterAlternateScreen)?;
                terminal::enable_raw_mode()?;
                oauth_status = Some(format!("OAuth re-auth failed: {e}"));
                model.error = Some(format!("OAuth re-auth failed: {e}"));
                // Fall through to form loop so user can cancel or retry
            }
        }
    }

    loop {
        terminal.draw(|frame| render(frame, model, oauth_status.as_deref()))?;

        if let Event::Key(key) = event::read()? {
            // Ctrl+O or Enter in reauth mode: start OAuth flow
            let trigger_oauth = (key.code == KeyCode::Char('o')
                && key.modifiers.contains(KeyModifiers::CONTROL))
                || (key.code == KeyCode::Enter && model.is_reauth());

            if trigger_oauth {
                let jmap_url = model.jmap_url.trim().to_string();
                if jmap_url.is_empty() || !jmap_url.starts_with("https://") {
                    model.error = Some("JMAP URL required for OAuth".into());
                    continue;
                }

                match run_oauth_flow(terminal, model, &jmap_url) {
                    Ok(()) => return Ok(SetupResult::Configured),
                    Err(e) => {
                        // Re-enter alternate screen (browser flow left it)
                        io::stdout().execute(EnterAlternateScreen)?;
                        terminal::enable_raw_mode()?;
                        oauth_status = Some(format!("OAuth failed: {e}"));
                        model.error = Some(format!("OAuth failed: {e}"));
                    }
                }
                continue;
            }

            let input = match key.code {
                KeyCode::Esc => SetupInput::Cancel,
                KeyCode::Enter => SetupInput::Submit,
                KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => {
                    SetupInput::PrevField
                }
                KeyCode::Tab => SetupInput::NextField,
                KeyCode::BackTab => SetupInput::PrevField,
                KeyCode::Char(c) => SetupInput::InsertChar(c),
                KeyCode::Backspace => SetupInput::Backspace,
                _ => continue,
            };

            match model.update(input) {
                SetupTransition::Continue => {}
                SetupTransition::Finished(outcome) => return Ok(outcome),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// OAuth flow — leaves TUI, opens browser, returns
// ---------------------------------------------------------------------------

fn run_oauth_flow(
    _terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    model: &SetupModel,
    jmap_url: &str,
) -> anyhow::Result<()> {
    // Leave alternate screen so the user can see the browser prompt
    io::stdout().execute(LeaveAlternateScreen)?;
    terminal::disable_raw_mode()?;

    eprintln!("Starting OAuth sign-in for {}...", jmap_url);
    eprintln!("A browser window will open for authorization.");
    eprintln!();

    // We're called from inside #[tokio::main], so a nested Runtime would panic.
    // Hand this worker thread's tasks off and drive the flow on the existing runtime.
    let handle = tokio::runtime::Handle::current();
    let jmap_url_owned = jmap_url.to_string();
    let (flow, identity, refresh_token) = tokio::task::block_in_place(|| {
        handle.block_on(async move {
            let redirect = neverlight_mail_oauth::LocalServerRedirect::bind("Neverlight Mail TUI")
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?;

            let redirect_uri = redirect.redirect_uri();
            eprintln!("Listening for redirect on {redirect_uri}");

            let app_info = AppInfo {
                client_name: "Neverlight Mail TUI".into(),
                client_uri: "https://neverlight.com".into(),
                software_id: "neverlight-mail-tui".into(),
                software_version: env!("CARGO_PKG_VERSION").into(),
                redirect_uri: redirect_uri.clone(),
            };

            let flow = neverlight_mail_oauth::OAuthFlow::discover_and_register(
                &jmap_url_owned,
                &app_info,
                neverlight_mail_core::session::OAUTH_SCOPE,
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
                .ok_or_else(|| anyhow::anyhow!("OAuth server did not return a refresh token"))?;

            eprintln!("Authorization successful!");

            // Who the server says this is, to refuse a duplicate (#26).
            let identity =
                ServerIdentity::fetch_with_token(&jmap_url_owned, &token_set.access_token)
                    .await
                    .map_err(|e| anyhow::anyhow!("Couldn't open the account: {e}"))?;

            anyhow::Ok((flow, identity, refresh_token))
        })
    })?;

    // Save account config
    let username = model.username.trim().to_string();
    let label = if model.label.trim().is_empty() {
        username.clone()
    } else {
        model.label.trim().to_string()
    };
    let email_addresses = parse_email_list(&model.email);
    let mut multi = MultiAccountFileConfig::load()
        .map_err(|e| anyhow::anyhow!(e))?
        .unwrap_or_default();
    // A new account must not be one already configured; checked before the
    // refresh token is stored, so a refused duplicate stores nothing.
    let account_id = match model.account_id() {
        Some(id) => id.to_string(),
        None => {
            let new = NewAccount {
                jmap_url,
                username: &username,
                identity: Some(&identity),
            };
            ensure_new(&multi.accounts, &new).map_err(|e| anyhow::anyhow!(e))?;
            new_account_id()
        }
    };

    let refresh_token_plaintext =
        match neverlight_mail_core::keyring::set_oauth_refresh(&account_id, &refresh_token) {
            Ok(()) => None,
            Err(e) => {
                log::warn!("Keyring unavailable for OAuth ({}), using plaintext", e);
                Some(refresh_token.clone())
            }
        };

    // Preserve existing config fields (capabilities, email addresses, etc.) for reauth
    let existing = multi.accounts.iter().find(|a| a.id == account_id);
    let (caps, history_sync, emails_resolved) = if let Some(ex) = existing {
        (
            ex.capabilities.clone(),
            ex.history_sync,
            if email_addresses.is_empty() {
                ex.email_addresses.clone()
            } else {
                email_addresses
            },
        )
    } else {
        (
            AccountCapabilities::default(),
            HistorySync::Off,
            email_addresses,
        )
    };

    let fac = FileAccountConfig {
        id: account_id,
        label,
        jmap_url: jmap_url.to_string(),
        username,
        auth: AuthBackend::OAuth {
            issuer: flow.issuer().to_string(),
            client_id: flow.client_id().to_string(),
            resource: flow.resource().to_string(),
            token_endpoint: flow.token_endpoint().to_string(),
            refresh_token_plaintext,
        },
        email_addresses: emails_resolved,
        capabilities: caps,
        history_sync,
        server_identity: Some(identity),
    };

    if let Some(pos) = multi.accounts.iter().position(|a| a.id == fac.id) {
        multi.accounts[pos] = fac;
    } else {
        multi.accounts.push(fac);
    }
    multi
        .save()
        .map_err(|e| anyhow::anyhow!("Failed to save config: {e}"))?;

    eprintln!("Account configured. Starting mail client...");
    Ok(())
}

// ---------------------------------------------------------------------------
// Render — reads SetupModel fields, zero logic
// ---------------------------------------------------------------------------

fn render(frame: &mut Frame, model: &SetupModel, oauth_status: Option<&str>) {
    let area = frame.area();

    // Center a dialog box
    let is_token_only = matches!(
        model.request,
        neverlight_mail_core::setup::SetupRequest::TokenOnly { .. }
    );
    let is_reauth = model.is_reauth();
    let dialog_w = 60u16.min(area.width.saturating_sub(4));
    let dialog_h = if is_token_only || is_reauth {
        12u16
    } else {
        22u16
    }
    .min(area.height.saturating_sub(2));
    let x = (area.width.saturating_sub(dialog_w)) / 2;
    let y = (area.height.saturating_sub(dialog_h)) / 2;
    let dialog = Rect::new(x, y, dialog_w, dialog_h);

    frame.render_widget(Clear, dialog);

    let title = format!(" {} ", model.title());
    let block = Block::default().title(title).borders(Borders::ALL);
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);

    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(""));

    let field_w = inner.width.saturating_sub(16) as usize;

    if is_reauth {
        // Reauth: show read-only account info
        lines.push(Line::from(Span::styled(
            format!("  Account:  {}", model.label),
            Style::default().fg(Color::White),
        )));
        lines.push(Line::from(Span::styled(
            format!("  Server:   {}", model.jmap_url),
            Style::default().fg(Color::DarkGray),
        )));
        lines.push(Line::from(Span::styled(
            format!("  Username: {}", model.username),
            Style::default().fg(Color::DarkGray),
        )));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "  Authorization expired. Press Enter to re-authorize.",
            Style::default().fg(Color::Yellow),
        )));
    } else {
        // JMAP fields only
        let text_fields: [(FieldId, &str); 5] = [
            (FieldId::Label, "       Label"),
            (FieldId::JmapUrl, "    JMAP URL"),
            (FieldId::Username, "    Username"),
            (FieldId::Token, "       Token"),
            (FieldId::Email, "  From Email"),
        ];

        for (field, label) in &text_fields {
            render_text_field(&mut lines, model, *field, label, field_w);
        }
    }

    lines.push(Line::from(""));

    // OAuth status
    if let Some(status) = oauth_status {
        lines.push(Line::from(Span::styled(
            format!("  {}", status),
            Style::default().fg(Color::Yellow),
        )));
        lines.push(Line::from(""));
    }

    // Error message
    if let Some(ref err) = model.error {
        lines.push(Line::from(Span::styled(
            format!("  {}", err),
            Style::default().fg(Color::Red),
        )));
        lines.push(Line::from(""));
    }

    // Help line
    if is_reauth {
        lines.push(Line::from(Span::styled(
            "  Enter: re-authorize  Esc: quit",
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        if !is_token_only {
            lines.push(Line::from(Span::styled(
                "  Ctrl+O: sign in with browser (OAuth)",
                Style::default().fg(Color::Cyan),
            )));
        }
        lines.push(Line::from(Span::styled(
            "  Tab: next  Shift-Tab: prev  Enter: save  Esc: quit",
            Style::default().fg(Color::DarkGray),
        )));
    }

    let paragraph = Paragraph::new(lines);
    frame.render_widget(paragraph, inner);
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
