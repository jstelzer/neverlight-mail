//! The move picker (`m`, #334): what's typed, then the folders that match.

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph};

use crate::app::{MOVE_KEYS, MovePicker};

pub(super) fn render(frame: &mut Frame, picker: &MovePicker, area: Rect) {
    let popup = super::centered_rect(60, 60, area);
    frame.render_widget(Clear, popup);
    let block = Block::default()
        .title(format!(" Move to ({MOVE_KEYS}) "))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let [subject, filter, rows] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(inner);
    frame.render_widget(
        Paragraph::new(picker.thread.latest.subject.as_str())
            .style(Style::default().fg(Color::DarkGray)),
        subject,
    );
    frame.render_widget(
        Paragraph::new(format!("Folder: {}_", picker.filter))
            .style(Style::default().fg(Color::Cyan)),
        filter,
    );
    let shown = picker.shown();
    if shown.is_empty() {
        frame.render_widget(Paragraph::new("No folder matches."), rows);
        return;
    }
    let items: Vec<ListItem> = shown
        .iter()
        .map(|d| ListItem::new(d.path.as_str()))
        .collect();
    let list = List::new(items).highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    let mut at = ListState::default().with_selected(Some(picker.selected));
    frame.render_stateful_widget(list, rows, &mut at);
}
