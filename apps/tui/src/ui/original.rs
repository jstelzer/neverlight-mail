//! The original shown inline (#36): the page as an image in the reading
//! pane, scrolled by cropping, and its links, numbered, under it.

use neverlight_mail_core::config::OriginalPlace;
use neverlight_mail_html_view::protocol::RemoteContent;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui_image::Image;

use crate::app::{App, OriginalOrigin, OriginalShowing};

/// Link rows shown at most; the rest open by number all the same.
const LINK_ROWS: u16 = 6;

/// Draw the inline original over `area`. False when none is shown inline,
/// so the pane shows the conversation.
pub fn render(frame: &mut Frame, app: &mut App, area: Rect) -> bool {
    let Some(view) = app
        .original
        .as_ref()
        .filter(|v| v.place == OriginalPlace::Inline)
    else {
        return false;
    };
    let remote = match view.remote {
        RemoteContent::Blocked => "remote content blocked, L loads",
        RemoteContent::Allowed => "remote content loaded",
    };
    let title = match view.origin {
        OriginalOrigin::Asked => format!(" Original: {} ({remote}; Esc closes) ", view.subject),
        // Shown by itself (#215): Esc is the way back to the text.
        OriginalOrigin::Trusted => format!(
            " Original: {} (a trusted sender, {remote}; Esc shows the text) ",
            view.subject
        ),
    };
    let links: Vec<Line> = view
        .links
        .iter()
        .enumerate()
        .map(|(i, link)| {
            let number = Span::raw(format!("{:>3} ", i + 1));
            let url = Span::styled(link.url.clone(), Style::default().fg(Color::DarkGray));
            if link.text.is_empty() {
                Line::from(vec![number, url])
            } else {
                Line::from(vec![number, Span::raw(format!("{} ", link.text)), url])
            }
        })
        .collect();
    let links_title = if view.typed.is_empty() {
        " Links: a number, then Enter, opens one ".to_string()
    } else {
        format!(" Link {}_ ", view.typed)
    };
    let loading = matches!(view.showing, OriginalShowing::Loading);

    let link_rows = if links.is_empty() {
        0
    } else {
        (links.len() as u16).min(LINK_ROWS) + 2
    };
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(link_rows)])
        .split(area);
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(sections[0]);
    frame.render_widget(block, sections[0]);
    if link_rows > 0 {
        let list = Paragraph::new(links).block(
            Block::default()
                .title(links_title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        frame.render_widget(list, sections[1]);
    }
    if loading {
        frame.render_widget(Paragraph::new("Loading the original…"), inner);
    } else if let Some(protocol) = app.original_page(inner) {
        frame.render_widget(Image::new(protocol), inner);
    }
    true
}
