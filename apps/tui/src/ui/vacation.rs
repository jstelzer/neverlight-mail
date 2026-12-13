//! The auto-reply panel (`A`, #178): on/off, the first day away, the day
//! back, the subject, and the text.

use neverlight_mail_core::vacation::AutoReply;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

use crate::app::{Field, PANEL_KEYS, PanelStep, VacationPanel};

pub(super) fn render(frame: &mut Frame, panel: &VacationPanel, area: Rect) {
    let popup = super::centered_rect(70, 70, area);
    frame.render_widget(Clear, popup);
    let (title, form) = match &panel.step {
        PanelStep::Loading => (" Auto-reply: reading… (Esc closes) ".to_string(), None),
        PanelStep::Editing(form) => (format!(" Auto-reply ({PANEL_KEYS}) "), Some(form)),
        PanelStep::Saving(form) => (" Auto-reply: saving… ".to_string(), Some(form)),
    };
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let Some(form) = form else {
        return;
    };

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(inner);
    let style = |field: Field| match form.field == field {
        true => Style::default().fg(Color::Cyan),
        false => Style::default(),
    };
    let hint = |text: &str, blank: &str| match text.is_empty() {
        true => Span::styled(blank.to_string(), Style::default().fg(Color::DarkGray)),
        false => Span::raw(text.to_string()),
    };
    let on = match form.fields.reply {
        AutoReply::On => "on",
        AutoReply::Off => "off",
    };
    let lines = [
        (
            Field::Reply,
            "Auto-reply: ",
            Span::raw(format!("{on} (Space)")),
        ),
        (
            Field::From,
            "First day away: ",
            hint(&form.fields.from, "now (YYYY-MM-DD)"),
        ),
        (
            Field::Back,
            "Back on: ",
            hint(&form.fields.back, "until turned off (YYYY-MM-DD)"),
        ),
        (
            Field::Subject,
            "Subject: ",
            hint(&form.fields.subject, "the server's"),
        ),
    ];
    for (row, (field, label, value)) in rows.iter().zip(lines) {
        let line = Line::from(vec![Span::styled(label, style(field)), value]);
        frame.render_widget(Paragraph::new(line), *row);
    }
    let text_block = Block::default()
        .borders(Borders::TOP)
        .title(" Reply ")
        .border_style(match form.field == Field::Text {
            true => Style::default().fg(Color::Cyan),
            false => Style::default().fg(Color::DarkGray),
        });
    frame.render_widget(&form.text, text_block.inner(rows[4]));
    frame.render_widget(text_block, rows[4]);
}
