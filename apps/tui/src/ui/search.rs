//! Search (#222) on screen: the query line while typing (with "did you
//! mean"), the order in the list's title, each row's snippet under it, and
//! under the list what the results cover (#233).

use neverlight_mail_core::email::SnippetPart;
use neverlight_mail_core::models::ThreadSummary;
use neverlight_mail_core::search::{SearchRow, ServerStatus};
use ratatui::prelude::*;
use ratatui::widgets::{Block, ListItem, Paragraph};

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
fn title(search: &SearchState) -> String {
    format!(" Search · {} (o) ", order_label(search.order))
}

/// The list while it shows search results: its title, its rows, and what
/// they cover.
pub(super) fn listing<'a>(
    app: &'a App,
    search: &'a SearchState,
) -> (String, Vec<ListItem<'a>>, Option<&'static str>) {
    let status = search.results.as_ref().map(|r| r.server_status());
    let coverage = status.and_then(|status| coverage(&status, app.threads.len()));
    (title(search), items(app, search), coverage)
}

/// The list's border with `coverage` along its bottom.
pub(super) fn with_coverage<'a>(block: Block<'a>, coverage: Option<&'static str>) -> Block<'a> {
    match coverage {
        Some(text) => {
            block.title_bottom(Line::from(text).style(Style::default().fg(Color::Yellow)))
        }
        None => block,
    }
}

/// Under the list until a server answers: the rows come from this device,
/// whose bodies are only those of mail that was opened (#233). Once every
/// server asked has answered, nothing; a failed one is on the status line.
fn coverage(status: &ServerStatus, rows: usize) -> Option<&'static str> {
    match (status, rows) {
        (ServerStatus::NotAsked, 0) => {
            Some(" No matches on this device · Enter searches the server ")
        }
        (ServerStatus::NotAsked, _) => Some(
            " From this device: bodies only of mail you've opened · Enter searches the server ",
        ),
        (ServerStatus::Asking, _) => Some(" Searching the server… "),
        (ServerStatus::Answered { .. }, _) => None,
    }
}

/// The list's rows: each thread's line, and under it what matched.
fn items<'a>(app: &'a App, search: &'a SearchState) -> Vec<ListItem<'a>> {
    let active = app.active_account_id();
    app.threads
        .iter()
        .map(|thread| {
            // By identity: a moved thread leaves `threads` first (#236).
            let row = search
                .results
                .as_ref()
                .and_then(|results| results.row(&thread.account_id, &thread.thread_id));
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

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
