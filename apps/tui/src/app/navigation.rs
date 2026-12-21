use crossterm::event::{KeyCode, KeyEvent, MouseEventKind};

use neverlight_mail_core::reply::ReplyScope;

use crate::compose::ComposeMode;

use neverlight_mail_core::config::OriginalPlace;

use super::{App, AppEvent, Focus, Phase, SearchMode, original};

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
            match self.search {
                Some(_) => self.search_more(),
                None => self.spawn_load_more(),
            }
        }
    }

    fn move_up(&mut self) {
        match self.focus {
            Focus::Folders => {
                if self.selected_folder > 0 {
                    self.selected_folder -= 1;
                    self.leave_search();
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
                    self.leave_search();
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
            Focus::Folders => {
                self.leave_search();
                self.spawn_load_threads();
            }
            Focus::Messages => self.spawn_open_conversation(),
            Focus::Body => {}
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> AppEvent {
        // Compose mode gets priority
        if self.compose.is_some() {
            return self.handle_compose_key(key);
        }
        if self
            .search
            .as_ref()
            .is_some_and(|s| s.mode == SearchMode::Typing)
        {
            return self.handle_search_key(key.code);
        }
        if self.vacation.is_some() {
            return self.handle_vacation_key(key);
        }
        if self.rules.panel.is_some() {
            return self.handle_rules_key(key);
        }
        if self.masked_panel.is_some() {
            return self.handle_masked_key(key.code);
        }
        if self.contacts_panel.is_some() {
            return self.handle_contacts_key(key.code);
        }
        if self.folder_panel.is_some() {
            return self.handle_folder_key(key.code);
        }
        if self.move_picker.is_some() {
            return self.handle_move_key(key.code);
        }
        if self.trusted.panel.is_some() {
            return self.handle_trust_key(key.code);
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
            KeyCode::Char('m') => self.open_move_picker(),
            KeyCode::Char('/') => self.start_search(),
            // On search results: Esc goes back to the folder, `o` changes
            // the order.
            KeyCode::Esc if self.search.is_some() => self.exit_search(),
            KeyCode::Char('o') if self.search.is_some() => self.next_search_order(),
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
            KeyCode::Char('F') => self.open_folder_panel(),
            KeyCode::Char('S') => self.open_rules(),
            KeyCode::Char('O') => self.show_original(original::Wanted::Preferred),
            KeyCode::Char('W') => {
                self.show_original(original::Wanted::Only(OriginalPlace::Window));
            }
            KeyCode::Char('I') => {
                self.show_original(original::Wanted::Only(OriginalPlace::Inline));
            }
            KeyCode::Char('P') => self.switch_original_place(),
            KeyCode::Char('T') => self.next_mark_read(),
            KeyCode::Char('t') => self.open_trust_panel(),
            KeyCode::Char('N') => self.next_notice(),
            KeyCode::Char('L') => self.load_original_remote(),
            KeyCode::Char(n @ '1'..='9') => {
                let idx = (n as usize) - ('1' as usize);
                if idx < self.accounts.len() && idx != self.active_account {
                    let left = std::mem::replace(&mut self.active_account, idx);
                    // A refresh of it under way is dropped.
                    self.check_for_new_mail(left);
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
                        self.leave_search();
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
        let Some(search) = &mut self.search else {
            return AppEvent::Continue;
        };
        match key {
            KeyCode::Esc => self.exit_search(),
            KeyCode::Enter => self.submit_search(),
            KeyCode::Tab => self.take_suggestion(),
            KeyCode::Backspace => {
                search.query.pop();
                self.search_typed();
            }
            KeyCode::Char(c) => {
                search.query.push(c);
                self.search_typed();
            }
            _ => {}
        }
        AppEvent::Continue
    }

    pub fn handle_mouse(&mut self, kind: MouseEventKind, col: u16, row: u16) {
        let typing = self
            .search
            .as_ref()
            .is_some_and(|s| s.mode == SearchMode::Typing);
        if self.compose.is_some() || self.move_picker.is_some() || typing {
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
                        self.leave_search();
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
                        self.leave_search();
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
                        self.leave_search();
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
