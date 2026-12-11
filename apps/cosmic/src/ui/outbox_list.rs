//! An account's outbox (#11), in the list pane: each message with where it
//! stands, and Retry, Edit and Discard.

use cosmic::Element;
use cosmic::iced::Length;
use cosmic::widget;
use neverlight_mail_core::datefmt;
use neverlight_mail_core::drafts::{OutboxItem, SendState};

use crate::app::{Message, OutboxMsg};

/// The Outbox row's label in the sidebar: how many wait, and how many failed.
pub fn sidebar_label(items: &[OutboxItem]) -> String {
    match items
        .iter()
        .filter(|i| matches!(i.state, SendState::Failed { .. }))
        .count()
    {
        0 => format!("  Outbox ({})", items.len()),
        failed => format!("  Outbox ({}, {failed} failed)", items.len()),
    }
}

pub fn view<'a>(account_id: &'a str, items: &'a [OutboxItem]) -> Element<'a, Message> {
    let mut col = widget::Column::new().spacing(8).padding(8);
    col = col.push(widget::text::title4("Outbox"));
    for item in items {
        col = col.push(row(account_id, item));
    }
    widget::scrollable(col).height(Length::Fill).into()
}

fn row<'a>(account_id: &'a str, item: &'a OutboxItem) -> Element<'a, Message> {
    let subject = if item.subject.is_empty() {
        "(no subject)"
    } else {
        item.subject.as_str()
    };
    let action = |make: fn(String, _) -> OutboxMsg| {
        Message::Outbox(make(account_id.to_owned(), item.id.clone()))
    };
    let mut buttons = widget::Row::new().spacing(4);
    // A message being sent can't be changed.
    if !matches!(item.state, SendState::Sending { .. }) {
        buttons = buttons
            .push(widget::button::standard("Retry").on_press(action(OutboxMsg::Retry)))
            .push(widget::button::standard("Edit").on_press(action(OutboxMsg::Edit)))
            .push(widget::button::destructive("Discard").on_press(action(OutboxMsg::Discard)));
    }
    widget::container(
        widget::Column::new()
            .spacing(4)
            .push(widget::text::body(subject.to_owned()))
            .push(widget::text::caption(format!("To {}", item.to)))
            .push(widget::text::caption(status(&item.state)))
            .push(buttons),
    )
    .padding(8)
    .class(cosmic::theme::Container::Card)
    .width(Length::Fill)
    .into()
}

/// What a message's state says in its row.
fn status(state: &SendState) -> String {
    match state {
        SendState::Queued { attempts: 0, .. } => "Waiting to send".into(),
        SendState::Queued {
            next_attempt_at,
            last_error,
            ..
        } => {
            let at = datefmt::list_date(next_attempt_at / 1000, "");
            let why = last_error.as_deref().unwrap_or("not sent");
            format!("Retrying at {at}: {why}")
        }
        SendState::Sending { .. } => "Sending…".into(),
        SendState::Failed { error, .. } => format!("Not sent: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neverlight_mail_core::drafts::DraftId;

    fn item(state: SendState) -> OutboxItem {
        OutboxItem {
            id: DraftId::new(),
            account_id: "a".into(),
            to: "bob@example.com".into(),
            subject: "Hi".into(),
            queued_at: 0,
            state,
        }
    }

    #[test]
    fn the_sidebar_counts_what_failed() {
        let waiting = SendState::Queued {
            attempts: 0,
            next_attempt_at: 0,
            last_error: None,
        };
        let failed = SendState::Failed {
            attempts: 1,
            error: "refused".into(),
        };
        assert_eq!(sidebar_label(&[item(waiting.clone())]), "  Outbox (1)");
        assert_eq!(
            sidebar_label(&[item(waiting), item(failed.clone())]),
            "  Outbox (2, 1 failed)"
        );
        assert_eq!(status(&failed), "Not sent: refused");
        assert_eq!(status(&SendState::Sending { since: 0 }), "Sending…");
    }
}
