//! Masked Email (`M`, #177): the list (site, address, what happens to its
//! mail, the selected one highlighted), or the offer of a new sign-in for
//! an account signed in before the app asked for it.

use neverlight_mail_core::masked_email::MaskedState;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};

use crate::app::{
    App, FormFor, MASKED_KEYS, MaskedList, MaskedPanel, NewField, NewForm, SIGN_IN_KEYS, Sending,
    masked_rows, state_label,
};

pub(super) fn render(frame: &mut Frame, app: &App, panel: &MaskedPanel, area: Rect) {
    let Some(acct) = app.accounts.get(panel.account_idx()) else {
        return;
    };
    let label = &acct.config.label;
    match panel {
        MaskedPanel::List(list) => render_list(frame, app, list, area),
        MaskedPanel::SignInOffer { failed, .. } => {
            let popup = super::centered_rect(60, 30, area);
            frame.render_widget(Clear, popup);
            let mut lines = vec![
                Line::from("Sign in again to use Masked Email.").bold(),
                Line::from(""),
                Line::from(format!(
                    "{label} signed in before the app asked for Masked Email. \
                     A new browser sign-in asks for it; mail keeps working either way."
                )),
            ];
            if let Some(why) = failed {
                lines.push(Line::from(""));
                lines.push(Line::styled(
                    format!("Last try: {why}"),
                    Style::default().fg(Color::Red),
                ));
            }
            let offer = Paragraph::new(lines).wrap(Wrap { trim: true }).block(
                Block::default()
                    .title(format!(" Masked Email ({SIGN_IN_KEYS}) "))
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::Cyan)),
            );
            frame.render_widget(offer, popup);
        }
    }
}

fn render_list(frame: &mut Frame, app: &App, panel: &MaskedList, area: Rect) {
    let popup = super::centered_rect(80, 70, area);
    frame.render_widget(Clear, popup);
    let Some(acct) = app.accounts.get(panel.account_idx) else {
        return;
    };
    let popup = match &panel.new {
        Some(form) => {
            let [list, new] =
                Layout::vertical([Constraint::Min(3), Constraint::Length(4)]).areas(popup);
            render_new(frame, form, new);
            list
        }
        None => popup,
    };
    let rows = masked_rows(acct.masked.list());
    let site_width = rows
        .iter()
        .map(|m| m.site().unwrap_or("").chars().count())
        .max()
        .unwrap_or(0)
        .clamp(4, 32);
    let items: Vec<ListItem> = rows
        .iter()
        .map(|m| {
            let site: String = m.site().unwrap_or("—").chars().take(site_width).collect();
            let state = match panel.changing.as_deref() == Some(m.id.as_str()) {
                true => "saving…".to_string(),
                false => state_label(m.state).to_string(),
            };
            let style = match m.state {
                MaskedState::Enabled | MaskedState::Pending => Style::default(),
                MaskedState::Disabled => Style::default().fg(Color::Yellow),
                MaskedState::Deleted => Style::default().fg(Color::DarkGray),
            };
            ListItem::new(Line::from(vec![
                Span::raw(format!("{site:<site_width$}  ")),
                Span::raw(format!("{}  ", m.email)),
                Span::styled(state, style),
            ]))
        })
        .collect();
    let title = format!(" Masked Email: {} ({MASKED_KEYS}) ", acct.config.label);
    let list = List::new(items)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan)),
        )
        .highlight_style(Style::default().bg(Color::DarkGray).bold())
        .highlight_symbol("▸ ");
    let mut state = ListState::default();
    state.select(
        panel
            .selected
            .as_ref()
            .and_then(|id| rows.iter().position(|m| &m.id == id)),
    );
    frame.render_stateful_widget(list, popup, &mut state);
}

/// `n` or Enter: the address's site and note, the one being typed marked.
fn render_new(frame: &mut Frame, form: &NewForm, area: Rect) {
    let field = |label: &str, value: &str, this: NewField| {
        let typing = form.field == this && form.sending == Sending::No;
        let style = match typing {
            true => Style::default().bold(),
            false => Style::default().fg(Color::Gray),
        };
        Line::from(vec![
            Span::styled(format!("{label:<6}"), style),
            Span::raw(value.to_owned()),
            Span::raw(if typing { "▏" } else { "" }),
        ])
    };
    let title = match (&form.address, form.sending) {
        (FormFor::New, Sending::Yes) => " New address: making it… ".to_string(),
        (FormFor::New, Sending::No) => format!(" New address ({}) ", form.keys()),
        (FormFor::Edit { email, .. }, Sending::Yes) => format!(" {email}: saving… "),
        (FormFor::Edit { email, .. }, Sending::No) => format!(" {email} ({}) ", form.keys()),
    };
    let lines = vec![
        field("Site", &form.site, NewField::Site),
        field("Note", &form.note, NewField::Note),
    ];
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    frame.render_widget(Paragraph::new(lines).block(block), area);
}
