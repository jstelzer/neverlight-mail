//! The Outbox row under the folders and its list (#11).

use neverlight_mail_core::datefmt;
use neverlight_mail_core::drafts::{OutboxItem, SendState};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, List, ListItem, ListState};

use crate::app::App;

/// The Outbox row: how many wait, and a mark if any failed.
pub(super) fn folder_row(app: &App) -> ListItem<'static> {
    let items = &app.outbox.items;
    let failed = items
        .iter()
        .filter(|i| matches!(i.state, SendState::Failed { .. }))
        .count();
    let label = match failed {
        0 => format!("Outbox ({})", items.len()),
        n => format!("Outbox ({}, {n} failed)", items.len()),
    };
    let color = if failed > 0 {
        Color::Red
    } else {
        Color::Yellow
    };
    ListItem::new(label).style(Style::default().fg(color))
}

/// The outbox list, in the conversations pane.
pub(super) fn render(frame: &mut Frame, app: &App, area: Rect, border_style: Style) {
    let rows: Vec<ListItem> = app.outbox.items.iter().map(row).collect();
    let list = List::new(rows)
        .block(
            Block::default()
                .title(" Outbox ")
                .borders(Borders::ALL)
                .border_style(border_style),
        )
        .highlight_style(Style::default().bg(Color::DarkGray).bold())
        .highlight_symbol("▸ ");
    let mut state = ListState::default();
    state.select(Some(app.outbox.selected));
    frame.render_stateful_widget(list, area, &mut state);
}

fn row(item: &OutboxItem) -> ListItem<'static> {
    let (status, color) = status(&item.state);
    let subject = if item.subject.is_empty() {
        "(no subject)"
    } else {
        item.subject.as_str()
    };
    ListItem::new(vec![
        Line::from(format!("{} — {subject}", item.to)),
        Line::from(Span::styled(
            format!("  {status}"),
            Style::default().fg(color),
        )),
    ])
}

/// What a message's state says in its row.
fn status(state: &SendState) -> (String, Color) {
    match state {
        SendState::Queued { attempts: 0, .. } => ("Waiting to send".into(), Color::Yellow),
        SendState::Queued {
            next_attempt_at,
            last_error,
            ..
        } => {
            let at = datefmt::list_date(next_attempt_at / 1000, "");
            let why = last_error.as_deref().unwrap_or("not sent");
            (format!("Retrying at {at}: {why}"), Color::Yellow)
        }
        SendState::Sending { .. } => ("Sending…".into(), Color::Cyan),
        SendState::Failed { error, .. } => (format!("Not sent: {error}"), Color::Red),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_state_says_where_the_message_stands() {
        let waiting = SendState::Queued {
            attempts: 0,
            next_attempt_at: 0,
            last_error: None,
        };
        assert_eq!(status(&waiting).0, "Waiting to send");
        let retrying = SendState::Queued {
            attempts: 2,
            next_attempt_at: 1_700_000_000_000,
            last_error: Some("offline".into()),
        };
        let (text, _) = status(&retrying);
        assert!(text.starts_with("Retrying at "), "{text}");
        assert!(text.ends_with(": offline"), "{text}");
        assert_eq!(status(&SendState::Sending { since: 0 }).0, "Sending…");
        let failed = SendState::Failed {
            attempts: 1,
            error: "refused".into(),
        };
        assert_eq!(status(&failed), ("Not sent: refused".into(), Color::Red));
    }
}
