//! Search (#222) on screen: the query line while typing (with "did you
//! mean"), the order in the list's title, and each row's snippet under it.

use neverlight_mail_core::email::SnippetPart;
use neverlight_mail_core::models::ThreadSummary;
use neverlight_mail_core::search::SearchRow;
use ratatui::prelude::*;
use ratatui::widgets::{ListItem, Paragraph};

use crate::app::{App, SearchMode, SearchState, order_label};

/// The status line while a search is typed; `false` if none is.
pub(super) fn render_status(frame: &mut Frame, app: &App, area: Rect) -> bool {
    let Some(search) = &app.search else {
        return false;
    };
    if search.mode != SearchMode::Typing {
        return false;
    }
    let line = Paragraph::new(format!("/{}_", search.query))
        .style(Style::default().fg(Color::Cyan).bold());
    frame.render_widget(line, area);
    let hint = match (&search.suggestion, &search.results) {
        (Some(s), _) => format!("Did you mean: {} (Tab) ", s.query),
        (None, Some(_)) => format!("{} cached · Enter asks the server ", app.threads.len()),
        (None, None) => "Enter searches · Esc cancels ".to_string(),
    };
    let hint = Paragraph::new(hint)
        .style(Style::default().fg(Color::Yellow))
        .alignment(Alignment::Right);
    frame.render_widget(hint, area);
    true
}

/// The list's title while it shows search results.
pub(super) fn title(search: &SearchState) -> String {
    format!(" Search · {} (o) ", order_label(search.order))
}

/// The list's rows: each thread's line, and under it what matched.
pub(super) fn items<'a>(app: &'a App, search: &'a SearchState) -> Vec<ListItem<'a>> {
    let rows: Vec<&SearchRow> = search
        .results
        .iter()
        .flat_map(|results| results.rows())
        .collect();
    let active = app.active_account_id();
    app.threads
        .iter()
        .enumerate()
        .map(|(i, thread)| {
            let row = rows.get(i).copied();
            let account = match thread.account_id == active {
                true => None,
                false => Some(app.account_label(&thread.account_id)),
            };
            item(thread, row, account)
        })
        .collect()
}

fn item(
    thread: &ThreadSummary,
    row: Option<&SearchRow>,
    account: Option<String>,
) -> ListItem<'static> {
    let marker = if thread.unread_count > 0 {
        "● "
    } else {
        "  "
    };
    let star = if thread.is_starred { "★ " } else { "" };
    let mut first = vec![Span::raw(format!("{marker}{star}"))];
    if let Some(label) = account {
        first.push(Span::styled(
            format!("[{label}] "),
            Style::default().fg(Color::Magenta),
        ));
    }
    first.push(Span::raw(format!("{} — ", thread.participants.join(", "))));
    let snippet = row.and_then(|r| r.snippet.as_ref());
    match snippet.and_then(|s| s.subject.as_ref()) {
        Some(parts) => first.extend(spans(parts)),
        None => first.push(Span::raw(thread.latest.subject.clone())),
    }
    let mut lines = vec![Line::from(first)];
    if let Some(preview) = snippet.and_then(|s| s.preview.as_ref()) {
        let mut under = vec![Span::raw("    ")];
        under.extend(spans(preview));
        lines.push(Line::from(under).style(Style::default().fg(Color::DarkGray)));
    }
    ListItem::new(lines)
}

/// Snippet text, what matched in bold yellow.
fn spans(parts: &[SnippetPart]) -> Vec<Span<'static>> {
    parts
        .iter()
        .map(|part| match part {
            SnippetPart::Text(text) => Span::raw(text.replace('\n', " ")),
            SnippetPart::Match(text) => {
                Span::styled(text.clone(), Style::default().fg(Color::Yellow).bold())
            }
        })
        .collect()
}
