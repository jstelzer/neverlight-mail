use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};
use ratatui_image::StatefulImage;

use crate::app::{App, Focus, LayoutRects, ListEnd};
use crate::compose::{ComposeField, ComposeStep};

mod contacts;
mod masked_email;
mod original;
mod outbox;
mod search;
mod vacation;

pub fn render(frame: &mut Frame, app: &mut App) {
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(frame.area());

    let main_area = outer[0];
    let status_area = outer[1];

    // Three-column layout: folders | messages | body
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(20),
            Constraint::Percentage(30),
            Constraint::Percentage(50),
        ])
        .split(main_area);

    // Save layout rects for mouse hit-testing
    app.layout_rects = LayoutRects {
        folders: columns[0],
        messages: columns[1],
        body: columns[2],
    };

    render_folders(frame, app, columns[0]);
    render_messages(frame, app, columns[1]);
    render_body(frame, app, columns[2]);
    if let Some(selected) = app.attachment_list {
        render_attachment_list(frame, app, columns[2], selected);
    }
    render_status(frame, app, status_area);

    // Compose overlay (renders on top)
    if app.compose.is_some() {
        render_compose(frame, app, main_area);
    }
    if let Some(panel) = &app.vacation {
        vacation::render(frame, panel, main_area);
    }
    if let Some(panel) = &app.masked_panel {
        masked_email::render(frame, app, panel, main_area);
    }
    if let Some(panel) = &app.contacts_panel {
        contacts::render_book(frame, app, panel, main_area);
    }
}

fn render_folders(frame: &mut Frame, app: &App, area: Rect) {
    // Split: folder list on top, connection info at bottom
    let conn_height = (app.accounts.len() as u16 + 2).min(area.height); // 1 per account + border
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(conn_height)])
        .split(area);

    let conn_area = chunks[1];

    // -- Folder list --
    let folders = app.active_folders();
    let depths = neverlight_mail_core::mailbox::folder_depths(folders);
    let mut items: Vec<ListItem> = folders
        .iter()
        .zip(depths)
        .map(|(f, depth)| {
            // Children sit under their parent, indented by depth.
            let indent = "  ".repeat(depth);
            let label = if f.unread_count > 0 {
                format!("{indent}{} ({})", f.name, f.unread_count)
            } else {
                format!("{indent}{}", f.name)
            };
            ListItem::new(label)
        })
        .collect();
    if app.outbox_shown() {
        items.push(outbox::folder_row(app));
    }

    let border_style = if app.focus == Focus::Folders {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let list = List::new(items)
        .block(
            Block::default()
                .title(" Folders ")
                .borders(Borders::ALL)
                .border_style(border_style),
        )
        .highlight_style(Style::default().bg(Color::DarkGray).bold())
        .highlight_symbol("▸ ");

    let mut state = ListState::default();
    state.select(Some(app.selected_folder));
    frame.render_stateful_widget(list, chunks[0], &mut state);

    // -- Connection info --
    render_conn_info(frame, app, conn_area);
}

fn render_conn_info(frame: &mut Frame, app: &App, area: Rect) {
    let mut lines: Vec<Line> = Vec::new();
    for (i, acct) in app.accounts.iter().enumerate() {
        let active = i == app.active_account;
        let (symbol, style) = if acct.client.is_some() {
            ("●", Style::default().fg(Color::Green))
        } else if acct.reconnect_attempts > 0 {
            ("↻", Style::default().fg(Color::Yellow))
        } else {
            ("○", Style::default().fg(Color::Red))
        };

        let mut spans = vec![Span::styled(symbol, style), Span::raw(" ")];

        let label_style = if active {
            Style::default().bold()
        } else {
            Style::default().fg(Color::DarkGray)
        };
        spans.push(Span::styled(&acct.config.label, label_style));

        if acct.reconnect_attempts > 0 {
            spans.push(Span::styled(
                format!(" retry#{}", acct.reconnect_attempts),
                Style::default().fg(Color::Yellow),
            ));
        }
        // The status line has the details; this column is narrow.
        if acct.auto_reply.summary().is_some() {
            spans.push(Span::styled(" ↩ away", Style::default().fg(Color::Yellow)));
        }

        lines.push(Line::from(spans));
    }

    let block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(Color::DarkGray));
    let paragraph = Paragraph::new(lines).block(block);
    frame.render_widget(paragraph, area);
}

fn render_messages(frame: &mut Frame, app: &App, area: Rect) {
    let border_style = if app.focus == Focus::Messages {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    if app.in_outbox() {
        outbox::render(frame, app, area, border_style);
        return;
    }
    let search_rows = app
        .search
        .as_ref()
        .filter(|s| s.results.is_some())
        .map(|s| search::listing(app, s));
    let (title, mut items, coverage) = match search_rows {
        Some(found) => found,
        None => (" Conversations ".to_string(), thread_items(app), None),
    };
    if app.list_end == ListEnd::LoadingMore {
        items.push(ListItem::new("  Loading more…").style(Style::default().fg(Color::DarkGray)));
    }

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(border_style);
    let list = List::new(items)
        .block(search::with_coverage(block, coverage))
        .highlight_style(Style::default().bg(Color::DarkGray).bold())
        .highlight_symbol("▸ ");

    let mut state = ListState::default();
    state.select(Some(app.selected_thread));
    frame.render_stateful_widget(list, area, &mut state);
}

/// A folder's rows: one line per thread.
fn thread_items(app: &App) -> Vec<ListItem<'static>> {
    app.threads
        .iter()
        .map(|t| {
            let marker = if t.unread_count > 0 { "● " } else { "  " };
            let star = if t.is_starred { "★ " } else { "" };
            let count = if t.message_count > 1 {
                format!(" ({})", t.message_count)
            } else {
                String::new()
            };
            let senders = t.participants.join(", ");
            ListItem::new(format!(
                "{marker}{star}{senders}{count} — {}",
                t.latest.subject
            ))
        })
        .collect()
}

fn render_body(frame: &mut Frame, app: &mut App, area: Rect) {
    if original::render(frame, app, area) {
        return;
    }
    let text = app
        .body_text
        .as_deref()
        .unwrap_or("Press Enter on a conversation to read it.");

    let border_style = if app.focus == Focus::Body {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let has_image = !app.image_protos.is_empty();
    let has_attachments = !app.attachment_info.is_empty();

    // Build title with attachment info
    let proto = app.image_protocol_label();
    let title = if has_attachments {
        let total = app.attachment_info.len();
        let img_count = app
            .attachment_info
            .iter()
            .filter(|(_, m, _)| m.starts_with("image/"))
            .count();
        if img_count > 0 {
            format!(" Preview [{total} attachments, {img_count} images] ({proto}) ")
        } else {
            format!(" Preview [{total} attachments] ({proto}) ")
        }
    } else {
        format!(" Preview ({proto}) ")
    };

    if has_image {
        // Split: text top (60%), image bottom (40%)
        let sections = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
            .split(area);

        // Text section
        let paragraph = Paragraph::new(text)
            .block(
                Block::default()
                    .title(title.as_str())
                    .borders(Borders::ALL)
                    .border_style(border_style),
            )
            .wrap(Wrap { trim: false })
            .scroll((app.body_scroll, 0));
        frame.render_widget(paragraph, sections[0]);

        // Image section
        let img_title = if app.image_protos.len() > 1 {
            format!(
                " \u{25c0} {}/{} \u{25b6} ",
                app.image_index + 1,
                app.image_protos.len()
            )
        } else {
            String::new()
        };
        let img_block = Block::default()
            .title(img_title.as_str())
            .borders(Borders::ALL)
            .border_style(border_style);
        let img_inner = img_block.inner(sections[1]);
        frame.render_widget(img_block, sections[1]);

        if let Some(proto) = app.image_protos.get_mut(app.image_index) {
            frame.render_stateful_widget(StatefulImage::default(), img_inner, proto);
        }
    } else {
        // No images — full text preview
        let paragraph = Paragraph::new(text)
            .block(
                Block::default()
                    .title(title.as_str())
                    .borders(Borders::ALL)
                    .border_style(border_style),
            )
            .wrap(Wrap { trim: false })
            .scroll((app.body_scroll, 0));
        frame.render_widget(paragraph, area);
    }
}

fn render_compose(frame: &mut Frame, app: &App, area: Rect) {
    let state = match &app.compose {
        Some(s) => s,
        None => return,
    };

    // Centered overlay: 80% width, 80% height
    let popup_area = centered_rect(80, 80, area);
    frame.render_widget(Clear, popup_area);

    let title = match &state.step {
        ComposeStep::Editing => " Compose (Ctrl-S send, Ctrl-A attach, Esc close, Ctrl-X discard) ",
        ComposeStep::Attaching(_) => " Attach a file (Enter attaches, Esc cancels) ",
        ComposeStep::ConfirmDiscard => " Discard this draft? y discards, any other key keeps it ",
        ComposeStep::Sending => " Sending… ",
    };
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(popup_area);
    frame.render_widget(block, popup_area);

    // Split inner into: To | Cc | Subject (1 line each) | Body (rest) | Attachments
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(inner);

    // To field
    let to_style = if state.active_field == ComposeField::To {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default()
    };
    let to_line = format!("To: {}", state.to);
    frame.render_widget(Paragraph::new(to_line).style(to_style), rows[0]);

    let cc_style = if state.active_field == ComposeField::Cc {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default()
    };
    let cc_line = format!("Cc: {}", state.cc);
    frame.render_widget(Paragraph::new(cc_line).style(cc_style), rows[1]);

    // Subject field
    let subj_style = if state.active_field == ComposeField::Subject {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default()
    };
    let subj_line = format!("Subject: {}", state.subject);
    frame.render_widget(Paragraph::new(subj_line).style(subj_style), rows[2]);

    // Body (tui-textarea)
    let body_block = Block::default().borders(Borders::TOP).border_style(
        if state.active_field == ComposeField::Body {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        },
    );
    frame.render_widget(&state.body, body_block.inner(rows[3]));
    frame.render_widget(body_block, rows[3]);

    frame.render_widget(Paragraph::new(attachments_line(state)), rows[4]);

    // Contacts for what's typed in To or Cc (#179), over the lines below.
    match state.active_field {
        ComposeField::To => contacts::render_suggestions(frame, state, rows[0], inner),
        ComposeField::Cc => contacts::render_suggestions(frame, state, rows[1], inner),
        _ => {}
    }
}

/// The attachments row: the path being typed after Ctrl-A, else the list,
/// the picked one highlighted while the row has focus.
fn attachments_line(state: &crate::compose::ComposeState) -> Line<'static> {
    let focused = state.active_field == ComposeField::Attachments;
    let label_style = if focused {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default()
    };
    if let ComposeStep::Attaching(path) = &state.step {
        return Line::from(vec![
            Span::styled("Attach: ", Style::default().fg(Color::Cyan)),
            Span::raw(format!("{path}_")),
        ]);
    }
    let mut spans = vec![Span::styled("Attachments: ", label_style)];
    if state.attachments.is_empty() {
        spans.push(Span::styled(
            "none (Ctrl-A attaches a file)",
            Style::default().fg(Color::DarkGray),
        ));
    }
    for (i, a) in state.attachments.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("  "));
        }
        let text = format!(
            "{} ({})",
            a.filename,
            crate::compose::human_size(a.data.len())
        );
        let style = if focused && i == state.selected_attachment {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default()
        };
        spans.push(Span::styled(text, style));
    }
    if focused && !state.attachments.is_empty() {
        spans.push(Span::styled(
            "   ←/→ pick, Delete removes",
            Style::default().fg(Color::DarkGray),
        ));
    }
    Line::from(spans)
}

/// The open conversation's attachments (`v`), over the bottom of the
/// preview: name, type and size, the selected row highlighted.
fn render_attachment_list(frame: &mut Frame, app: &App, area: Rect, selected: usize) {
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

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

fn render_status(frame: &mut Frame, app: &App, area: Rect) {
    if !search::render_status(frame, app, area) {
        let status = Paragraph::new(app.status.as_str()).style(Style::default().fg(Color::Yellow));
        frame.render_widget(status, area);
        // The active account's auto-reply, while on, at the right (#178).
        if let Some(what) = app.active().auto_reply.summary() {
            let notice = Paragraph::new(format!("Auto-reply {what} (A) "))
                .style(Style::default().fg(Color::Yellow).bold())
                .alignment(Alignment::Right);
            frame.render_widget(notice, area);
        }
    }
}
