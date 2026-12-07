use cosmic::iced::Length;
use cosmic::widget;
use cosmic::Element;

use crate::app::{ListEnd, Message};
use neverlight_mail_core::models::ThreadSummary;

use crate::dnd_models::DraggedThread;

pub struct MessageListState<'a> {
    pub threads: &'a [ThreadSummary],
    pub selected: Option<usize>,
    pub list_end: &'a ListEnd,
    pub search_active: bool,
    pub search_query: &'a str,
}

pub fn search_input_id() -> widget::Id {
    widget::Id::new("search-input")
}

/// Render the thread list for the selected folder (or search hits).
pub fn view<'a>(state: MessageListState<'a>) -> Element<'a, Message> {
    let MessageListState {
        threads,
        selected,
        list_end,
        search_active,
        search_query,
    } = state;
    let mut col = widget::Column::new().spacing(2).padding(8);

    if search_active {
        let input = widget::text_input("Search all mail...", search_query)
            .on_input(Message::SearchQueryChanged)
            .on_submit(|_| Message::SearchExecute)
            .id(search_input_id());
        let clear_btn = widget::button::text("Clear").on_press(Message::SearchClear);
        col = col.push(
            widget::Row::new()
                .push(widget::container(input).width(Length::Fill))
                .push(clear_btn)
                .spacing(4)
                .align_y(cosmic::iced::Alignment::Center),
        );
    }

    if threads.is_empty() {
        col = col.push(widget::text::body("No conversations"));
        return widget::scrollable(col).height(Length::Fill).into();
    }

    for (index, thread) in threads.iter().enumerate() {
        let star = if thread.is_starred { "★ " } else { "" };
        let unread = if thread.unread_count > 0 { "● " } else { "" };
        let count = if thread.message_count > 1 {
            format!(" ({})", thread.message_count)
        } else {
            String::new()
        };
        let subject = widget::text::body(format!("{unread}{star}{}", thread.latest.subject));
        let meta = widget::text::caption(format!(
            "{}{count} — {}",
            thread.participants.join(", "),
            neverlight_mail_core::datefmt::list_date(thread.latest.timestamp, &thread.latest.date)
        ));
        let row_content = widget::Column::new().push(subject).push(meta).spacing(2);

        let mut btn = widget::button::custom(row_content)
            .on_press(Message::OpenThread(index))
            .width(Length::Fill);
        if selected == Some(index) {
            btn = btn.class(cosmic::theme::Button::Suggested);
        }

        let thread_id = thread.thread_id.clone();
        let mailbox_id = thread.latest.context_mailbox_id.clone();
        let source_account_id = thread.account_id.clone();
        let source = widget::dnd_source::<Message, DraggedThread>(btn)
            .drag_content(move || DraggedThread {
                source_account_id: source_account_id.clone(),
                thread_id: thread_id.clone(),
                source_mailbox_id: mailbox_id.clone(),
            })
            .drag_threshold(8.0);

        col = col.push(source);
    }

    match list_end {
        ListEnd::More(_) => {
            col = col.push(widget::space().height(4));
            col = col.push(
                widget::button::text("Load more")
                    .on_press(Message::LoadMoreThreads)
                    .width(Length::Fill),
            );
        }
        ListEnd::LoadingMore => {
            col = col.push(widget::space().height(4));
            col = col.push(widget::text::caption("Loading more…"));
        }
        ListEnd::End => {}
    }

    widget::scrollable(col).height(Length::Fill).into()
}
