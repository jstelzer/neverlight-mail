//! Trusted senders in the cards (#215): a card's Trust sender choice, and
//! a trusted sender's message as its original in place of the text.

use std::collections::BTreeMap;

use cosmic::Element;
use cosmic::iced::{Alignment, ContentFit, Length};
use cosmic::widget;
use neverlight_mail_core::trust::{self, TrustLevel, TrustedSender};
use neverlight_mail_html_view::protocol::RemoteContent;

use crate::app::original::PAGE_WIDTH;
use crate::app::{InlineOriginal, InlineOriginals, Message, TrustMsg};

/// What the cards need: each account's trusted senders and the originals.
pub struct Trust<'a> {
    pub senders: &'a BTreeMap<String, Vec<TrustedSender>>,
    pub inline: &'a InlineOriginals,
}

/// The choices, in the order `level_at` reads them.
const CHOICES: [&str; 3] = [
    "Ask each time",
    "Always show the original",
    "Always show it with remote content",
];

fn level_at(choice: usize) -> Option<TrustLevel> {
    match choice {
        1 => Some(TrustLevel::Original),
        2 => Some(TrustLevel::OriginalAndRemote),
        _ => None,
    }
}

fn choice_of(level: Option<TrustLevel>) -> usize {
    match level {
        None => 0,
        Some(TrustLevel::Original) => 1,
        Some(TrustLevel::OriginalAndRemote) => 2,
    }
}

/// The choice for `address` in `account_id`.
pub fn picker<'a>(
    account_id: &str,
    address: String,
    level: Option<TrustLevel>,
) -> Element<'a, Message> {
    let account_id = account_id.to_string();
    widget::dropdown(&CHOICES[..], Some(choice_of(level)), move |choice| {
        Message::Trust(TrustMsg::Set {
            account_id: account_id.clone(),
            address: address.clone(),
            level: level_at(choice),
        })
    })
    .into()
}

/// A card's Trust sender choice: only when its From is one address.
pub fn card_picker<'a>(
    trust: &Trust<'a>,
    account_id: &str,
    from: &str,
) -> Option<Element<'a, Message>> {
    let address = trust::sender_of(from)?;
    let list = trust.senders.get(account_id).map_or(&[][..], Vec::as_slice);
    let level = trust::level_for(list, from);
    Some(
        widget::Row::new()
            .spacing(8)
            .align_y(Alignment::Center)
            .push(widget::text::caption("Trust sender:"))
            .push(picker(account_id, address, level))
            .into(),
    )
}

/// A loaded card's body: its original for a trusted sender, else `text`
/// (with why, when the original was asked for and not shown).
pub fn card_body<'a>(
    trust: &Trust<'a>,
    (account_id, email_id): (&str, &str),
    text: Option<Element<'a, Message>>,
) -> Option<Element<'a, Message>> {
    let note = match trust.inline.get(account_id, email_id) {
        None | Some(InlineOriginal::AsText) => return text,
        Some(InlineOriginal::Shown {
            page,
            links,
            remote,
        }) => {
            let mut column = widget::Column::new()
                .spacing(0)
                .push(banner(account_id, email_id, *remote));
            let mut strips = widget::Column::new().spacing(0);
            for strip in &page.strips {
                strips = strips.push(
                    widget::image(strip.clone())
                        .width(Length::Fill)
                        .content_fit(ContentFit::Contain),
                );
            }
            column = column.push(
                widget::container(strips)
                    .max_width(PAGE_WIDTH as f32)
                    .padding([8, 0]),
            );
            if let Some(links) = super::original::links(links) {
                column = column.push(links);
            }
            return Some(column.into());
        }
        Some(InlineOriginal::Loading(_)) => "Loading the original…".to_string(),
        Some(InlineOriginal::Asked(why)) => why.clone(),
        Some(InlineOriginal::Failed(why)) => {
            format!("Not shown as the original, though you trust the sender: {why}")
        }
    };
    let mut column = widget::Column::new()
        .spacing(4)
        .push(widget::text::caption(note));
    if let Some(text) = text {
        column = column.push(text);
    }
    Some(column.into())
}

fn banner<'a>(account_id: &str, email_id: &str, remote: RemoteContent) -> Element<'a, Message> {
    let (account_id, email_id) = (account_id.to_string(), email_id.to_string());
    let mut row = widget::Row::new()
        .spacing(8)
        .align_y(Alignment::Center)
        .push(widget::text::caption(
            "Shown as the original: you trust this sender",
        ));
    row = match remote {
        RemoteContent::Blocked => row
            .push(widget::text::caption("Remote content is blocked"))
            .push(
                widget::button::text("Load remote content").on_press(Message::Trust(
                    TrustMsg::LoadRemote {
                        account_id: account_id.clone(),
                        email_id: email_id.clone(),
                    },
                )),
            ),
        RemoteContent::Allowed => row.push(widget::text::caption(
            "Remote content loaded: the sender can see that and when you read it",
        )),
    };
    row.push(
        widget::button::text("Show as text").on_press(Message::Trust(TrustMsg::AsText {
            account_id,
            email_id,
        })),
    )
    .into()
}
