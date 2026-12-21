//! The original's dialog (#36): a banner saying whether remote content is
//! loaded (Load remote content while it isn't), the helper's snapshot of the
//! page in strips, the message's links under it, and Open in a window.

use cosmic::Element;
use cosmic::iced::{Alignment, ContentFit, Length};
use cosmic::widget;
use neverlight_mail_core::email::OriginalLink;
use neverlight_mail_html_view::protocol::RemoteContent;

use crate::app::original::{PAGE_WIDTH, Page};
use crate::app::{Message, OriginalMsg};

/// The scrolled page's height in the dialog, in logical pixels.
const PAGE_HEIGHT: f32 = 620.0;

pub struct DialogState<'a> {
    pub subject: &'a str,
    pub remote: RemoteContent,
    pub page: Option<&'a Page>,
    pub links: &'a [OriginalLink],
}

pub fn view(state: DialogState<'_>) -> Element<'_, Message> {
    let banner: Element<'_, Message> = match state.remote {
        RemoteContent::Blocked => widget::Row::new()
            .spacing(12)
            .align_y(Alignment::Center)
            .push(widget::text::body("Remote content is blocked").width(Length::Fill))
            .push(
                widget::button::standard("Load remote content")
                    .on_press(Message::Original(OriginalMsg::LoadRemote)),
            )
            .into(),
        RemoteContent::Allowed => widget::text::body(
            "Remote content loaded: the sender can see that and when you read it",
        )
        .into(),
    };

    let mut column = widget::Column::new().spacing(0);
    match state.page {
        Some(page) => {
            for strip in &page.strips {
                column = column.push(
                    widget::image(strip.clone())
                        .width(Length::Fill)
                        .content_fit(ContentFit::Contain),
                );
            }
        }
        None => {
            column = column.push(
                widget::container(widget::text::body("Loading the original…"))
                    .padding(16)
                    .width(Length::Fill),
            );
        }
    }
    if let Some(links) = links(state.links) {
        column = column.push(links);
    }

    widget::dialog()
        .title(state.subject.to_string())
        .width(Length::Fill)
        .max_width(PAGE_WIDTH as f32 + 64.0)
        .control(banner)
        .control(widget::scrollable(column).height(Length::Fixed(PAGE_HEIGHT)))
        .secondary_action(
            widget::button::standard("Close").on_press(Message::Original(OriginalMsg::Close)),
        )
        .tertiary_action(
            widget::button::text("Open in a window")
                .on_press(Message::Original(OriginalMsg::OpenWindow)),
        )
        .into()
}

/// The page's links, each opening as a followed link does; none if it has
/// none. The page is a picture, so this is how they're reached.
pub fn links(links: &[OriginalLink]) -> Option<Element<'_, Message>> {
    if links.is_empty() {
        return None;
    }
    let mut column = widget::Column::new()
        .spacing(4)
        .padding([12, 0])
        .push(widget::text::heading("Links"));
    for link in links {
        let label = if link.text.is_empty() {
            link.url.clone()
        } else {
            link.text.clone()
        };
        column = column.push(
            widget::Column::new()
                .push(
                    widget::button::link(label)
                        .on_press(Message::Original(OriginalMsg::OpenLink(link.url.clone()))),
                )
                .push(widget::text::caption(link.url.clone())),
        );
    }
    Some(column.into())
}
