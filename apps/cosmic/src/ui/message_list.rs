use cosmic::Element;
use cosmic::iced::Length;
use cosmic::widget;

use cosmic::iced::widget::text::Span;
use cosmic::iced::widget::{rich_text, span};
use neverlight_mail_core::email::SnippetPart;
use neverlight_mail_core::search::SearchRow;

use crate::app::search::{ORDERS, SearchList};
use crate::app::{ListEnd, Message};
use neverlight_mail_core::models::ThreadSummary;

use crate::dnd_models::DraggedThread;

pub struct MessageListState<'a> {
    pub threads: &'a [ThreadSummary],
    pub selected: Option<usize>,
    pub list_end: &'a ListEnd,
    /// While a search is up: its bar, header and each row's snippet.
    pub search: Option<SearchList<'a>>,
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
        search,
    } = state;
    let mut col = widget::Column::new().spacing(2).padding(8);

    if let Some(search) = &search {
        col = col.push(search_header(search));
    }

    if threads.is_empty() {
        col = col.push(widget::text::body("No conversations"));
        return widget::scrollable(col).height(Length::Fill).into();
    }

    for (index, thread) in threads.iter().enumerate() {
        let row = search
            .as_ref()
            .and_then(|s| s.rows.get(index).copied().flatten());
        let row_content = row_content(thread, row);

        let mut btn = widget::button::custom(row_content)
            .on_press(Message::OpenThread(index))
            .width(Length::Fill);
        if selected == Some(index) {
            btn = btn.class(cosmic::theme::Button::Suggested);
        }

        let thread_id = thread.thread_id.clone();
        let mailbox_id = thread.mailbox_id.clone();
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

    if search.as_ref().is_some_and(|s| s.more) {
        col = col.push(widget::space().height(4));
        col = col.push(
            widget::button::text("Load more")
                .on_press(Message::SearchMore)
                .width(Length::Fill),
        );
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

/// The search bar, the "did you mean" under it, what the results cover, and
/// the order's picker.
fn search_header<'a>(search: &SearchList<'a>) -> Element<'a, Message> {
    let mut col = widget::Column::new().spacing(2);
    let input = widget::text_input("Search: words, \"phrases\", from:, in:all…", search.query)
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
    if let Some(suggested) = search.suggestion {
        col = col.push(
            widget::Row::new()
                .spacing(4)
                .align_y(cosmic::iced::Alignment::Center)
                .push(widget::text::caption("Did you mean"))
                .push(
                    widget::button::link(suggested.to_string())
                        .on_press(Message::SearchTakeSuggestion),
                ),
        );
    }
    if let Some(coverage) = search.coverage {
        col = col.push(widget::text::caption(coverage));
    }
    let labels: Vec<&'static str> = ORDERS.iter().map(|(_, label)| *label).collect();
    let selected = ORDERS.iter().position(|(order, _)| *order == search.order);
    col.push(
        widget::Row::new()
            .spacing(8)
            .align_y(cosmic::iced::Alignment::Center)
            .push(widget::text::caption("Sort"))
            .push(widget::dropdown(
                labels,
                selected,
                Message::SearchOrderChosen,
            )),
    )
    .into()
}

/// A row's two lines (subject; senders and date), and for a search hit
/// what matched: the subject's matches in bold, the server's preview under.
fn row_content<'a>(
    thread: &ThreadSummary,
    row: Option<(&'a SearchRow, Option<&'a str>)>,
) -> Element<'a, Message> {
    let star = if thread.is_starred { "★ " } else { "" };
    let unread = if thread.unread_count > 0 { "● " } else { "" };
    let count = if thread.message_count > 1 {
        format!(" ({})", thread.message_count)
    } else {
        String::new()
    };
    let snippet = row.and_then(|(r, _)| r.snippet.as_ref());
    let subject: Element<'a, Message> = match snippet.and_then(|s| s.subject.as_ref()) {
        Some(parts) => {
            let mut spans = vec![span(format!("{unread}{star}"))];
            spans.extend(snippet_spans(parts));
            rich_text(spans).size(14).into()
        }
        None => widget::text::body(format!("{unread}{star}{}", thread.latest.subject)).into(),
    };
    let account = match row.and_then(|(_, label)| label) {
        Some(label) => format!("[{label}] "),
        None => String::new(),
    };
    let meta = widget::text::caption(format!(
        "{account}{}{count} — {}",
        thread.participants.join(", "),
        neverlight_mail_core::datefmt::list_date(thread.latest.timestamp, &thread.latest.date)
    ));
    let mut content = widget::Column::new().push(subject).push(meta).spacing(2);
    if let Some(preview) = snippet.and_then(|s| s.preview.as_ref()) {
        content = content.push(rich_text(snippet_spans(preview)).size(12));
    }
    content.into()
}

/// Snippet text as spans, what matched in bold.
fn snippet_spans(parts: &[SnippetPart]) -> Vec<Span<'static, (), cosmic::iced::Font>> {
    parts
        .iter()
        .map(|part| match part {
            SnippetPart::Text(text) => span(text.replace('\n', " ")),
            SnippetPart::Match(text) => span(text.clone()).font(cosmic::font::bold()),
        })
        .collect()
}
