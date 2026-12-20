//! The folder panel (`F`, #331): what can be done with the selected folder,
//! then the name to type or the delete to confirm.

use neverlight_mail_core::folders::delete_warning;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::app::{FolderChange, FolderPanel, FolderStep};

pub(super) fn render(frame: &mut Frame, panel: &FolderPanel, area: Rect) {
    let popup = super::centered_rect(60, 40, area);
    frame.render_widget(Clear, popup);
    let (title, mut lines) = match &panel.step {
        FolderStep::Menu => menu(panel),
        FolderStep::Asking { change, name } => (
            match change {
                FolderChange::Delete { .. } => " y delete · Esc back ".to_string(),
                _ => " Enter save · Esc back ".to_string(),
            },
            asking(change, name),
        ),
        FolderStep::Working { change, .. } => (
            " Working… ".to_string(),
            vec![Line::from(match change {
                FolderChange::Create { .. } => "Creating the folder…".to_string(),
                FolderChange::Rename(folder) => format!("Renaming {}…", folder.name),
                FolderChange::Delete { folder, .. } => format!("Deleting {}…", folder.name),
            })],
        ),
    };
    if let Some(error) = &panel.error {
        lines.push(Line::from(""));
        lines.push(Line::styled(error.clone(), Style::default().fg(Color::Red)));
    }
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    let text = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .block(block);
    frame.render_widget(text, popup);
}

fn menu(panel: &FolderPanel) -> (String, Vec<Line<'static>>) {
    let mut lines = vec![Line::from("n  New folder")];
    let title = match &panel.folder {
        None => " Folders (Esc closes) ".to_string(),
        Some(folder) => {
            let name = &folder.name;
            lines.push(Line::from(format!("s  New subfolder in {name}")));
            lines.push(Line::from(format!("r  Rename {name}")));
            lines.push(Line::from(format!("x  Delete {name}")));
            format!(" Folder: {name} (Esc closes) ")
        }
    };
    (title, lines)
}

fn asking(change: &FolderChange, name: &str) -> Vec<Line<'static>> {
    let heading = match change {
        FolderChange::Create { parent: None } => "New folder".to_string(),
        FolderChange::Create { parent: Some(p) } => format!("New folder in {}", p.name),
        FolderChange::Rename(folder) => format!("Rename {}", folder.name),
        FolderChange::Delete { folder, .. } => format!("Delete {}?", folder.name),
    };
    let body = match change {
        FolderChange::Delete { emails, .. } => delete_warning(*emails),
        _ => format!("Name: {name}▏"),
    };
    vec![Line::from(heading).bold(), Line::from(""), Line::from(body)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::folder;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn drawn(step: FolderStep, error: Option<String>) -> String {
        let panel = FolderPanel {
            account_idx: 0,
            folder: Some(folder("mb-2", "Receipts", None)),
            step,
            error,
        };
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("terminal");
        let frame = terminal
            .draw(|frame| render(frame, &panel, frame.area()))
            .expect("drawn");
        let cells = frame.buffer.content().iter();
        cells.map(|cell| cell.symbol()).collect()
    }

    #[test]
    fn a_delete_says_what_happens_to_the_mail_and_why_it_failed() {
        let menu = drawn(FolderStep::Menu, None);
        assert!(menu.contains("x  Delete Receipts"), "{menu}");

        let change = FolderChange::Delete {
            folder: crate::app::folders::FolderRef {
                mailbox_id: "mb-2".into(),
                name: "Receipts".into(),
            },
            emails: 3,
        };
        let name = String::new();
        let asked = drawn(FolderStep::Asking { change, name }, Some("refused".into()));
        for text in [
            "Delete Receipts?",
            "Its 3 messages move to Trash",
            "refused",
        ] {
            assert!(asked.contains(text), "{text}: {asked}");
        }
    }
}
