//! The open conversation's attachments (`v`), over the bottom of the
//! preview: name, type and size, the selected row highlighted.

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState};

use crate::app::App;

pub(super) fn render(frame: &mut Frame, app: &App, area: Rect, selected: usize) {
    let items: Vec<ListItem> = app
        .received_attachments()
        .map(|a| {
            let size = crate::compose::human_size(a.data.len());
            ListItem::new(format!("{}  {}  {size}", a.filename, a.mime_type))
        })
        .collect();
    let height = (items.len() as u16 + 2).min(area.height);
    let list_area = Rect {
        y: area.y + area.height - height,
        height,
        ..area
    };
    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" Attachments: {} ", crate::app::PICKER_KEYS))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan)),
        )
        .highlight_style(Style::default().bg(Color::DarkGray).bold());
    let mut state = ListState::default().with_selected(Some(selected));
    frame.render_widget(Clear, list_area);
    frame.render_stateful_widget(list, list_area, &mut state);
}
