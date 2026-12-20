use cosmic::app::Task;

use super::{AppModel, ListEnd, MailboxIdentity, Message, ShownList};

/// The row after moving one step from `selected` in a list of `len` rows.
fn stepped_selection(selected: Option<usize>, len: usize, step: Step) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match (selected, step) {
        (None, _) => 0,
        (Some(i), Step::Down) => (i + 1).min(len - 1),
        (Some(i), Step::Up) => i.saturating_sub(1),
    })
}

/// What a triage key does to the selected conversation (#12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Triage {
    Archive,
    /// To Trash.
    Delete,
    Star,
    Read,
}

/// Whether the list of keys is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum KeyHelp {
    #[default]
    Hidden,
    Shown,
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Up,
    Down,
}

impl AppModel {
    pub(super) fn handle_navigation(&mut self, message: Message) -> Task<Message> {
        let step = match message {
            Message::SelectionDown => Step::Down,
            Message::SelectionUp => Step::Up,
            Message::Triage(triage) => return self.triage(triage),
            Message::ToggleKeyHelp => {
                self.key_help = match self.key_help {
                    KeyHelp::Hidden => KeyHelp::Shown,
                    KeyHelp::Shown => KeyHelp::Hidden,
                };
                return Task::none();
            }
            Message::ActivateSelection => {
                let Some(index) = self.selected_thread else {
                    return Task::none();
                };
                return self.dispatch(Message::OpenThread(index));
            }
            _ => return Task::none(),
        };
        let Some(index) = stepped_selection(self.selected_thread, self.threads.len(), step) else {
            return Task::none();
        };
        if self.selected_thread == Some(index) {
            return Task::none();
        }
        let open = self.dispatch(Message::OpenThread(index));
        // Reaching the last row loads the next page.
        if index + 1 == self.threads.len() && matches!(self.list_end, ListEnd::More(_)) {
            return cosmic::task::batch(vec![open, self.dispatch(Message::LoadMoreThreads)]);
        }
        open
    }

    /// Act on the selected conversation, unless a dialog is open: a key
    /// meant for compose or setup never reaches the list.
    fn triage(&mut self, triage: Triage) -> Task<Message> {
        if self.compose_phase.is_open()
            || self.setup_model.is_some()
            || self.folder_dialog.is_some()
            || self.original.as_ref().is_some_and(|s| s.in_dialog())
        {
            return Task::none();
        }
        let Some(index) = self.selected_thread else {
            return Task::none();
        };
        self.dispatch(match triage {
            Triage::Archive => Message::Archive(index),
            Triage::Delete => Message::Trash(index),
            Triage::Star => Message::ToggleStar(index),
            Triage::Read => Message::ToggleRead(index),
        })
    }

    /// The list on screen, as the view picks it: the Outbox (`None`, its
    /// rows aren't threads), else the search's results, else a folder's
    /// threads.
    pub(super) fn shown_list(&self) -> Option<ShownList> {
        if self.outbox.open().is_some() {
            return None;
        }
        if self.search_phase.is_active() {
            return Some(ShownList::Search);
        }
        Some(ShownList::Folder(MailboxIdentity {
            account_id: self.active_account_id(),
            mailbox_id: self.selected_mailbox()?,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::{Step, stepped_selection};

    #[test]
    fn steps_clamp_at_both_ends() {
        assert_eq!(stepped_selection(Some(0), 3, Step::Up), Some(0));
        assert_eq!(stepped_selection(Some(2), 3, Step::Down), Some(2));
        assert_eq!(stepped_selection(Some(1), 3, Step::Down), Some(2));
    }

    #[test]
    fn first_step_selects_the_top_row() {
        assert_eq!(stepped_selection(None, 3, Step::Down), Some(0));
        assert_eq!(stepped_selection(None, 3, Step::Up), Some(0));
    }

    #[test]
    fn empty_list_has_no_selection() {
        assert_eq!(stepped_selection(Some(0), 0, Step::Down), None);
    }
}
