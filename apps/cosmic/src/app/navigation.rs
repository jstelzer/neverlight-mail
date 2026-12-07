use cosmic::app::Task;

use super::{AppModel, ListEnd, Message};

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
}

#[cfg(test)]
mod tests {
    use super::{stepped_selection, Step};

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
