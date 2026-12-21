use cosmic::Element;
use cosmic::iced::{ContentFit, Length};
use cosmic::widget;
use cosmic::widget::{image, markdown, text_editor};

use crate::app::masked_email::sent_to_line;
use crate::app::{ConversationEntry, DraftMsg, MaskedMsg, Message, OriginalMsg};
use crate::ui::trusted;
pub use crate::ui::trusted::Trust;
use neverlight_mail_core::masked_email::{self, MaskedEmail};
use neverlight_mail_core::models::{AttachmentData, MessageSummary, ThreadSummary};
use neverlight_mail_core::reply::ReplyScope;
use neverlight_mail_html_view::protocol::RemoteContent;

/// Render the conversation pane: the selected thread's emails as cards,
/// with an action toolbar for the row.
/// Whether the open folder is a Drafts mailbox, whose messages open for
/// editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderKind {
    Drafts,
    Other,
}

/// The open account and its masked addresses (#177), so a message sent to
/// one can say which site it was made for.
pub struct Masked<'a> {
    pub account_id: &'a str,
    pub list: &'a [MaskedEmail],
}

/// The message whose original is in the helper's window (#36), and whether
/// its remote content is loaded.
pub type OriginalShown<'a> = Option<(&'a str, RemoteContent)>;

pub fn view<'a>(
    masked: Masked<'a>,
    trust: Trust<'a>,
    original: OriginalShown<'a>,
    (selectable, folder): (bool, FolderKind),
    selected: Option<(usize, &'a ThreadSummary)>,
    conversation_state: (
        &'a [ConversationEntry],
        &'a [text_editor::Content],
        Option<&'a str>,
    ),
) -> Element<'a, Message> {
    let (conversation, conversation_editors, active_email_id) = conversation_state;
    if conversation.is_empty() {
        let hint = if selected.is_some() {
            "Loading conversation…"
        } else {
            "Select a conversation to read"
        };
        return widget::container(widget::text::body(hint))
            .padding(16)
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
    }
    conversation_view(
        masked,
        (&trust, original),
        conversation,
        conversation_editors,
        (selectable, folder),
        active_email_id,
        selected,
    )
}

fn conversation_view<'a>(
    masked: Masked<'a>,
    (trust, original): (&Trust<'a>, OriginalShown<'a>),
    conversation: &'a [ConversationEntry],
    conversation_editors: &'a [text_editor::Content],
    (selectable, folder): (bool, FolderKind),
    active_email_id: Option<&'a str>,
    selected: Option<(usize, &'a ThreadSummary)>,
) -> Element<'a, Message> {
    let mut col = widget::Column::new().spacing(0);

    // Toolbar for the thread row
    if let Some((index, thread)) = selected {
        col = col.push(toolbar(index, thread, selectable, folder));
    }

    // Stacked message cards
    for (entry_idx, entry) in conversation.iter().enumerate() {
        let is_active = active_email_id == Some(entry.email_id.as_str());

        let mut card_col = widget::Column::new().spacing(4);

        // Header
        card_col = card_col.push(message_header(&entry.summary));
        if let Some(m) = masked_email::sent_to(masked.list, &entry.summary.to, &entry.summary.cc) {
            card_col = card_col.push(masked_row(masked.account_id, m));
        }

        // Body
        if entry.loaded {
            let has_content = if selectable {
                conversation_editors
                    .get(entry_idx)
                    .is_some_and(|e| !e.text().trim().is_empty())
            } else {
                !entry.markdown_items.is_empty()
            };

            let text: Option<Element<'a, Message>> = if !has_content {
                None
            } else if selectable {
                conversation_editors.get(entry_idx).map(|editor| {
                    widget::container(widget::text_editor::text_editor(editor).on_action(
                        move |action| Message::ConversationBodyAction {
                            index: entry_idx,
                            action,
                        },
                    ))
                    .padding([8, 0])
                    .width(Length::Fill)
                    .into()
                })
            } else {
                let md = markdown::view(
                    &entry.markdown_items,
                    markdown::Settings::with_style(markdown::Style::from_palette(
                        cosmic::iced::Theme::Dark.palette(),
                    )),
                )
                .map(Message::LinkClicked);
                Some(
                    widget::container(md)
                        .padding([8, 0])
                        .width(Length::Fill)
                        .into(),
                )
            };
            let account_id = entry.summary.account_id.as_str();
            if let Some(body) = trusted::card_body(trust, (account_id, &entry.email_id), text) {
                card_col = card_col.push(body);
            }

            card_col = card_col.push(original_row(&entry.email_id, original));
            if let Some(picker) = trusted::card_picker(trust, account_id, &entry.summary.from) {
                card_col = card_col.push(picker);
            }

            if !entry.attachments.is_empty() {
                card_col = card_col.push(attachments_section(
                    &entry.attachments,
                    &entry.image_handles,
                    &entry.email_id,
                ));
            }
        } else {
            card_col = card_col.push(widget::text::body("Loading...").font(cosmic::iced::Font {
                style: cosmic::iced::font::Style::Italic,
                ..Default::default()
            }));
        }

        let container_class = if entry.is_sent {
            cosmic::style::Container::Primary
        } else {
            cosmic::style::Container::Card
        };

        let border_width = if is_active { 2.0 } else { 0.0 };

        let card = widget::container(card_col)
            .padding([8, 16])
            .width(Length::Fill)
            .class(container_class);

        // Wrap in a container with accent border when active
        let card_with_border: Element<'a, Message> = if is_active {
            widget::container(card)
                .width(Length::Fill)
                .style(move |theme: &cosmic::Theme| {
                    let cosmic = theme.cosmic();
                    cosmic::iced::widget::container::Style {
                        border: cosmic::iced::Border {
                            color: cosmic.accent_color().into(),
                            width: border_width,
                            radius: 8.0.into(),
                        },
                        ..Default::default()
                    }
                })
                .into()
        } else {
            card.into()
        };

        let email_id = entry.email_id.clone();
        let clickable =
            widget::mouse_area(card_with_border).on_press(Message::SetActiveConversation(email_id));

        col = col.push(
            widget::container(clickable)
                .padding([4, 0])
                .width(Length::Fill),
        );
    }

    widget::scrollable(col)
        .height(Length::Fill)
        .width(Length::Fill)
        .into()
}

/// Show original, and while this message's is shown, Load remote content
/// (or that it's loaded).
fn original_row<'a>(email_id: &str, original: OriginalShown<'a>) -> Element<'a, Message> {
    let show = widget::button::text("Show original")
        .on_press(Message::Original(OriginalMsg::Show(email_id.to_string())));
    let mut row = widget::Row::new()
        .spacing(8)
        .align_y(cosmic::iced::Alignment::Center)
        .push(show);
    match original {
        Some((shown, RemoteContent::Blocked)) if shown == email_id => {
            row = row
                .push(widget::text::caption("Remote content is blocked"))
                .push(
                    widget::button::text("Load remote content")
                        .on_press(Message::Original(OriginalMsg::LoadRemote)),
                );
        }
        Some((shown, RemoteContent::Allowed)) if shown == email_id => {
            row = row.push(widget::text::caption(
                "Remote content loaded: the sender can see that and when you read it",
            ));
        }
        _ => {}
    }
    row.into()
}

fn toolbar<'a>(
    index: usize,
    thread: &ThreadSummary,
    selectable: bool,
    folder: FolderKind,
) -> Element<'a, Message> {
    let star_label = if thread.is_starred {
        "\u{2605}"
    } else {
        "\u{2606}"
    };
    let read_label = if thread.unread_count > 0 {
        "Mark read"
    } else {
        "Mark unread"
    };
    let select_label = if selectable {
        "Rich text"
    } else {
        "Select text"
    };

    let mut toolbar = widget::Row::new().spacing(8);
    if folder == FolderKind::Drafts {
        toolbar = toolbar
            .push(widget::button::text("Edit draft").on_press(Message::Draft(DraftMsg::Edit)));
    }
    let toolbar = toolbar
        .push(widget::button::text("Reply").on_press(Message::ComposeReply(ReplyScope::Sender)))
        .push(widget::button::text("Reply all").on_press(Message::ComposeReply(ReplyScope::All)))
        .push(widget::button::text("Forward").on_press(Message::ComposeForward))
        .push(widget::button::text(star_label).on_press(Message::ToggleStar(index)))
        .push(widget::button::text(read_label).on_press(Message::ToggleRead(index)))
        .push(widget::button::text("Archive").on_press(Message::Archive(index)))
        .push(widget::button::text("Copy").on_press(Message::CopyBody))
        .push(widget::button::text(select_label).on_press(Message::ToggleSelectableView))
        .push(widget::button::destructive("Trash").on_press(Message::Delete(index)));

    widget::container(toolbar)
        .padding([8, 16])
        .width(Length::Fill)
        .into()
}

fn header_row<'a>(
    label: &'a str,
    value: impl Into<std::borrow::Cow<'a, str>> + 'a,
) -> Element<'a, Message> {
    widget::Row::new()
        .spacing(8)
        .push(
            widget::text::body(label)
                .width(Length::Fixed(80.0))
                .font(cosmic::iced::Font {
                    weight: cosmic::iced::font::Weight::Bold,
                    ..Default::default()
                }),
        )
        .push(widget::text::body(value).width(Length::Fill))
        .into()
}

/// "Masked: your masked address for shop.example.com (on)", and a button
/// that opens the dialog on it.
fn masked_row<'a>(account_id: &str, m: &'a MaskedEmail) -> Element<'a, Message> {
    widget::Row::new()
        .spacing(8)
        .align_y(cosmic::iced::Alignment::Center)
        .push(header_row("Masked:", sent_to_line(m)))
        .push(
            widget::button::text("Manage…").on_press(Message::MaskedEmail(MaskedMsg::Open(
                account_id.to_owned(),
                Some(m.id.clone()),
            ))),
        )
        .into()
}

fn message_header<'a>(msg: &'a MessageSummary) -> Element<'a, Message> {
    let mut col = widget::Column::new().spacing(4);
    col = col.push(header_row("From:", &msg.from));
    if !msg.to.is_empty() {
        col = col.push(header_row("To:", &msg.to));
    }
    col = col.push(header_row("Subject:", &msg.subject));
    col = col.push(header_row(
        "Date:",
        neverlight_mail_core::datefmt::full_date(msg.timestamp, &msg.date),
    ));
    if let Some(ref reply_to) = msg.reply_to {
        col = col.push(header_row("Reply-To:", reply_to));
    }
    col.into()
}

/// Render an email's attachments, each with a save button.
fn attachments_section<'a>(
    attachments: &[AttachmentData],
    image_handles: &[Option<image::Handle>],
    email_id: &str,
) -> Element<'a, Message> {
    let mut att_col = widget::Column::new().spacing(8);

    att_col = att_col.push(widget::text::heading(format!(
        "Attachments ({})",
        attachments.len()
    )));

    for (i, att) in attachments.iter().enumerate() {
        let mut card = widget::Column::new().spacing(4);

        // Image preview
        if let Some(Some(handle)) = image_handles.get(i) {
            card = card.push(
                widget::Image::new(handle.clone())
                    .content_fit(ContentFit::Contain)
                    .width(Length::Fill),
            );
        }

        // Filename, size, save button
        let size_str = human_size(att.data.len());
        let save_msg = Message::SaveConversationAttachment {
            email_id: email_id.to_string(),
            index: i,
        };
        let info = widget::Row::new()
            .spacing(8)
            .align_y(cosmic::iced::Alignment::Center)
            .push(
                widget::text::body(format!("{} ({})", att.filename, size_str)).width(Length::Fill),
            )
            .push(widget::button::suggested("Save").on_press(save_msg));

        card = card.push(info);

        att_col = att_col.push(
            widget::container(card)
                .padding(8)
                .width(Length::Fill)
                .class(cosmic::style::Container::Card),
        );
    }

    widget::container(att_col)
        .padding([8, 16])
        .width(Length::Fill)
        .into()
}

fn human_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}
