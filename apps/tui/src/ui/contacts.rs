//! Contacts (#179): compose's suggestions under To or Cc, and the address
//! book (`C`): a search line, then names and addresses, the picked one
//! highlighted.

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph};

use crate::app::{App, BOOK_KEYS, Book, ContactsPanel};
use crate::compose::ComposeState;

/// The suggestions for the field on `row`, in a box just under it, over
/// what's below.
pub(super) fn render_suggestions(frame: &mut Frame, state: &ComposeState, row: Rect, room: Rect) {
    let shown = state.suggestions.under(state.active_field);
    if shown.is_empty() {
        return;
    }
    let height = (shown.len() as u16 + 2).min(room.bottom().saturating_sub(row.bottom()));
    let area = Rect {
        x: row.x + 4,
        y: row.bottom(),
        width: row.width.saturating_sub(4).min(72),
        height,
    };
    let items: Vec<ListItem> = shown.iter().map(|c| ListItem::new(c.recipient())).collect();
    let list = List::new(items)
        .block(
            Block::default()
                .title(" ↑↓ · Enter fills in ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        )
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    let mut at = ListState::default().with_selected(Some(state.suggestions.selected));
    frame.render_widget(Clear, area);
    frame.render_stateful_widget(list, area, &mut at);
}

pub(super) fn render_book(frame: &mut Frame, app: &App, panel: &ContactsPanel, area: Rect) {
    let Some(acct) = app.accounts.get(panel.account_idx) else {
        return;
    };
    let popup = super::centered_rect(70, 70, area);
    frame.render_widget(Clear, popup);
    let block = Block::default()
        .title(format!(" Contacts: {} ({BOOK_KEYS}) ", acct.config.label))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let [search, rows] = Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(inner);
    frame.render_widget(
        Paragraph::new(format!("Search: {}_", panel.filter))
            .style(Style::default().fg(Color::Cyan)),
        search,
    );
    let shown = match (&panel.book, panel.shown()) {
        (Book::Loading, _) | (_, None) => {
            frame.render_widget(Paragraph::new("Loading…"), rows);
            return;
        }
        (Book::Loaded(_), Some(shown)) => shown,
    };
    if shown.is_empty() {
        let empty = match panel.filter.trim().is_empty() {
            true => "No contacts in this account's address books.",
            false => "No contact matches.",
        };
        frame.render_widget(Paragraph::new(empty), rows);
        return;
    }
    let items: Vec<ListItem> = shown
        .iter()
        .map(|c| match c.name.is_empty() {
            true => ListItem::new(c.email.clone()),
            false => ListItem::new(Line::from(vec![
                Span::raw(c.name.clone()),
                Span::styled(
                    format!("  {}", c.email),
                    Style::default().fg(Color::DarkGray),
                ),
            ])),
        })
        .collect();
    let list = List::new(items).highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    let mut at = ListState::default().with_selected(Some(panel.selected));
    frame.render_stateful_widget(list, rows, &mut at);
}
