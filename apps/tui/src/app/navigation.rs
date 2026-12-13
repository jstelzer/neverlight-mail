use crossterm::event::{KeyCode, KeyEvent, MouseEventKind};

use neverlight_mail_core::reply::ReplyScope;

use crate::compose::ComposeMode;

use neverlight_mail_core::config::OriginalPlace;

use super::{App, AppEvent, Focus, Phase, original};

impl App {
    /// Move the list selection by one row; reaching the last row loads
    /// the next page.
    fn step_selection(&mut self, direction: Step) {
        let next = match direction {
            Step::Up => self.selected_thread.checked_sub(1),
            Step::Down => Some(self.selected_thread + 1).filter(|&i| i < self.threads.len()),
        };
        let Some(next) = next else {
            return;
        };
        self.selected_thread = next;
        if next + 1 == self.threads.len() {
            self.spawn_load_more();
        }
    }

    fn move_up(&mut self) {
        match self.focus {
            Focus::Folders => {
                if self.selected_folder > 0 {
                    self.selected_folder -= 1;
                    self.spawn_load_threads();
                }
            }
            Focus::Messages => self.step_selection(Step::Up),
            Focus::Body => {
                self.body_scroll = self.body_scroll.saturating_sub(1);
            }
        }
    }

    fn move_down(&mut self) {
        match self.focus {
            Focus::Folders => {
                if self.selected_folder + 1 < self.folder_rows() {
                    self.selected_folder += 1;
                    self.spawn_load_threads();
                }
            }
            Focus::Messages => self.step_selection(Step::Down),
            Focus::Body => {
                self.body_scroll = self.body_scroll.saturating_add(1);
            }
        }
    }

    fn select(&mut self) {
        match self.focus {
            Focus::Folders => self.spawn_load_threads(),
            Focus::Messages => self.spawn_open_conversation(),
            Focus::Body => {}
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> AppEvent {
        // Compose mode gets priority
        if self.compose.is_some() {
            return self.handle_compose_key(key);
        }
        if self.search_active {
            return self.handle_search_key(key.code);
        }
        if self.vacation.is_some() {
            return self.handle_vacation_key(key);
        }
        if self.masked_panel.is_some() {
            return self.handle_masked_key(key.code);
        }
        if self.contacts_panel.is_some() {
            return self.handle_contacts_key(key.code);
        }
        if let Some(selected) = self.attachment_list {
            return self.handle_attachment_key(key, selected);
        }
        if let Some(event) = self.handle_original_key(key) {
            return event;
        }
        if let Some(event) = self.handle_outbox_key(key.code) {
            return event;
        }
        match key.code {
            KeyCode::Char('q') => return AppEvent::Quit,
            KeyCode::Tab => {
                self.focus = match self.focus {
                    Focus::Folders => Focus::Messages,
                    Focus::Messages => Focus::Body,
                    Focus::Body => Focus::Folders,
                };
            }
            KeyCode::BackTab => {
                self.focus = match self.focus {
                    Focus::Folders => Focus::Body,
                    Focus::Messages => Focus::Folders,
                    Focus::Body => Focus::Messages,
                };
            }
            KeyCode::Up | KeyCode::Char('k') => self.move_up(),
            KeyCode::Down | KeyCode::Char('j') => self.move_down(),
            KeyCode::Enter => self.select(),
            KeyCode::Char('s') => self.toggle_star(),
            KeyCode::Char('R') => self.toggle_read(),
            KeyCode::Char('d') => self.move_to_folder("trash"),
            KeyCode::Char('a') => self.move_to_folder("archive"),
            KeyCode::Char('/') => {
                self.search_active = true;
                self.search_query.clear();
                self.status = "Search: ".into();
            }
            KeyCode::Char('c') => self.start_compose(ComposeMode::New),
            KeyCode::Char('r') => self.start_compose(ComposeMode::Reply(ReplyScope::Sender)),
            // `g`roup reply, as in mutt (`R` toggles read).
            KeyCode::Char('g') => self.start_compose(ComposeMode::Reply(ReplyScope::All)),
            KeyCode::Char('f') => self.start_compose(ComposeMode::Forward),
            KeyCode::Char('e') => self.edit_draft(),
            KeyCode::Char('v') => self.open_attachment_list(),
            KeyCode::Char('A') => self.open_auto_reply(),
            KeyCode::Char('M') => self.open_masked_emails(),
            KeyCode::Char('C') => self.open_contacts(),
            KeyCode::Char('O') => self.show_original(original::Wanted::Preferred),
            KeyCode::Char('W') => {
                self.show_original(original::Wanted::Only(OriginalPlace::Window));
            }
            KeyCode::Char('I') => {
                self.show_original(original::Wanted::Only(OriginalPlace::Inline));
            }
            KeyCode::Char('P') => self.switch_original_place(),
            KeyCode::Char('L') => self.load_original_remote(),
            KeyCode::Char(n @ '1'..='9') => {
                let idx = (n as usize) - ('1' as usize);
                if idx < self.accounts.len() && idx != self.active_account {
                    self.active_account = idx;
                    self.selected_folder = 0;
                    self.selected_thread = 0;
                    self.threads.clear();
                    self.close_conversation();
                    self.outbox.items.clear();
                    self.outbox.selected = 0;
                    self.refresh_outbox();
                    if self.active().folders.is_empty() {
                        self.spawn_load_folders();
                    } else {
                        self.spawn_load_threads();
                    }
                    self.phase = Phase::Loading;
                    self.status = format!("Account: {}", self.active().config.label);
                }
            }
            KeyCode::Char('h') | KeyCode::Left
                if self.focus == Focus::Body
                    && self.image_protos.len() > 1
                    && self.image_index > 0 =>
            {
                self.image_index -= 1;
            }
            KeyCode::Char('l') | KeyCode::Right
                if self.focus == Focus::Body
                    && self.image_protos.len() > 1
                    && self.image_index + 1 < self.image_protos.len() =>
            {
                self.image_index += 1;
            }
            _ => {}
        }
        AppEvent::Continue
    }

    pub(super) fn handle_search_key(&mut self, key: KeyCode) -> AppEvent {
        match key {
            KeyCode::Esc => self.exit_search(),
            KeyCode::Enter => {
                if self.search_query.is_empty() {
                    self.exit_search();
                } else {
                    self.phase = Phase::Searching;
                    self.status = format!("Searching: {}…", self.search_query);
                    self.spawn_search();
                    // Exit search input mode so user can navigate results
                    self.search_active = false;
                }
            }
            KeyCode::Backspace => {
                self.search_query.pop();
                self.status = format!("Search: {}", self.search_query);
            }
            KeyCode::Char(c) => {
                self.search_query.push(c);
                self.status = format!("Search: {}", self.search_query);
            }
            _ => {}
        }
        AppEvent::Continue
    }

    pub fn handle_mouse(&mut self, kind: MouseEventKind, col: u16, row: u16) {
        if self.compose.is_some() || self.search_active {
            return;
        }

        let lr = &self.layout_rects;
        let in_rect = |r: &ratatui::prelude::Rect| {
            col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height
        };

        match kind {
            MouseEventKind::Down(_) => {
                if in_rect(&lr.folders.clone()) {
                    self.focus = Focus::Folders;
                    // Row within the pane (subtract border top)
                    let local_row = row.saturating_sub(lr.folders.y + 1) as usize;
                    if local_row < self.folder_rows() && local_row != self.selected_folder {
                        self.selected_folder = local_row;
                        self.spawn_load_threads();
                    }
                } else if in_rect(&lr.messages.clone()) {
                    self.focus = Focus::Messages;
                    let local_row = row.saturating_sub(lr.messages.y + 1) as usize;
                    if self.in_outbox() {
                        // Two lines a message.
                        let item = local_row / 2;
                        if item < self.outbox.items.len() {
                            self.outbox.selected = item;
                        }
                    } else if local_row < self.threads.len() {
                        self.selected_thread = local_row;
                        self.spawn_open_conversation();
                    }
                } else if in_rect(&lr.body.clone()) {
                    self.focus = Focus::Body;
                }
            }
            MouseEventKind::ScrollUp => {
                if in_rect(&lr.body.clone()) {
                    if !self.scroll_original(Step::Up, 3) {
                        self.body_scroll = self.body_scroll.saturating_sub(3);
                    }
                } else if in_rect(&lr.folders.clone()) {
                    if self.selected_folder > 0 {
                        self.selected_folder -= 1;
                        self.spawn_load_threads();
                    }
                } else if in_rect(&lr.messages.clone()) {
                    self.step_selection(Step::Up);
                }
            }
            MouseEventKind::ScrollDown => {
                if in_rect(&lr.body.clone()) {
                    if !self.scroll_original(Step::Down, 3) {
                        self.body_scroll = self.body_scroll.saturating_add(3);
                    }
                } else if in_rect(&lr.folders.clone()) {
                    if self.selected_folder + 1 < self.folder_rows() {
                        self.selected_folder += 1;
                        self.spawn_load_threads();
                    }
                } else if in_rect(&lr.messages.clone()) {
                    self.step_selection(Step::Down);
                }
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Step {
    Up,
    Down,
}
