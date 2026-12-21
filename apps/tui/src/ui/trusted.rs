//! Trusted senders (`t`, #215): an account's addresses and their levels.

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};

use crate::app::{TRUST_KEYS, TrustPanel, level_label};

const ABOUT: &str = "A trusted sender's newest message shows as its original, inline, \
when your mail server checked who sent it (DMARC); otherwise as text, with the reason. \
Remote content tells the sender you read it, and when.";

pub(super) fn render(frame: &mut Frame, panel: &TrustPanel, area: Rect) {
    let popup = super::centered_rect(70, 60, area);
    frame.render_widget(Clear, popup);
    let block = Block::default()
        .title(format!(
            " Trusted senders: {} ({TRUST_KEYS}) ",
            panel.account
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let [rows, about] = Layout::vertical([Constraint::Min(1), Constraint::Length(4)]).areas(inner);
    frame.render_widget(
        Paragraph::new(ABOUT)
            .wrap(Wrap { trim: true })
            .style(Style::default().fg(Color::DarkGray)),
        about,
    );
    if panel.rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No trusted senders. Open a message and press t to trust its sender."),
            rows,
        );
        return;
    }
    let items: Vec<ListItem> = panel
        .rows
        .iter()
        .map(|(address, level)| ListItem::new(format!("{address}  —  {}", level_label(*level))))
        .collect();
    let list = List::new(items).highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    let mut at = ListState::default().with_selected(Some(panel.selected));
    frame.render_stateful_widget(list, rows, &mut at);
}
