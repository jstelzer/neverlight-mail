use cosmic::Element;
use cosmic::iced::Length;
use cosmic::widget;
use cosmic::widget::text_editor;

use crate::app::{ContactsMsg, DraftMsg, Message, RecipientField, Suggestions};
use neverlight_mail_core::models::AttachmentData;

#[derive(Debug, Clone, PartialEq)]
pub enum ComposeMode {
    New,
    Reply,
    Forward,
    /// A saved draft, opened again.
    Draft,
}

pub struct ComposeViewState<'a> {
    pub mode: &'a ComposeMode,
    pub account_labels: &'a [String],
    pub selected_account: usize,
    pub from_addresses: &'a [String],
    pub from_selected: usize,
    pub to: &'a str,
    pub cc: &'a str,
    pub bcc: &'a str,
    pub suggestions: &'a Suggestions,
    pub subject: &'a str,
    pub body: &'a text_editor::Content,
    pub attachments: &'a [AttachmentData],
    pub error: Option<&'a str>,
    pub is_sending: bool,
    pub drag_hover: bool,
}

fn format_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn view<'a>(state: ComposeViewState<'a>) -> Element<'a, Message> {
    let ComposeViewState {
        mode,
        account_labels,
        selected_account,
        from_addresses,
        from_selected,
        to,
        cc,
        bcc,
        suggestions,
        subject,
        body,
        attachments,
        error,
        is_sending,
        drag_hover,
    } = state;

    let title = match mode {
        ComposeMode::New => "New Message",
        ComposeMode::Reply => "Reply",
        ComposeMode::Forward => "Forward",
        ComposeMode::Draft => "Draft",
    };

    let mut controls = widget::Column::new().spacing(12);

    // Account selector (shown when >1 account)
    if account_labels.len() > 1 {
        controls = controls.push(
            widget::Column::new()
                .spacing(4)
                .push(widget::text::body("Account"))
                .push(widget::dropdown(
                    account_labels,
                    Some(selected_account),
                    Message::ComposeAccountChanged,
                )),
        );
    }

    if from_addresses.len() > 1 {
        controls = controls.push(
            widget::Column::new()
                .spacing(4)
                .push(widget::text::body("From"))
                .push(widget::dropdown(
                    from_addresses,
                    Some(from_selected),
                    Message::ComposeFromChanged,
                )),
        );
    } else if let Some(addr) = from_addresses.first() {
        controls = controls.push(
            widget::Column::new()
                .spacing(4)
                .push(widget::text::body("From"))
                .push(widget::text::caption(addr)),
        );
    }

    controls = controls
        .push(
            widget::text_input("recipient@example.com", to)
                .id(RecipientField::To.input_id())
                .label("To")
                .on_input(Message::ComposeToChanged)
                .on_submit_maybe(choose_first(suggestions, RecipientField::To)),
        )
        .push(suggested(suggestions, RecipientField::To))
        .push(
            widget::text_input("", cc)
                .id(RecipientField::Cc.input_id())
                .label("Cc")
                .on_input(|v| Message::Draft(DraftMsg::CcChanged(v)))
                .on_submit_maybe(choose_first(suggestions, RecipientField::Cc)),
        )
        .push(suggested(suggestions, RecipientField::Cc))
        .push(
            widget::text_input("", bcc)
                .id(RecipientField::Bcc.input_id())
                .label("Bcc")
                .on_input(|v| Message::Draft(DraftMsg::BccChanged(v)))
                .on_submit_maybe(choose_first(suggestions, RecipientField::Bcc)),
        )
        .push(suggested(suggestions, RecipientField::Bcc))
        .push(
            widget::text_input("Subject", subject)
                .label("Subject")
                .on_input(Message::ComposeSubjectChanged),
        )
        .push(
            widget::text_editor::text_editor(body)
                .placeholder("Write your message...")
                .on_action(Message::ComposeBodyAction)
                .height(Length::Fixed(300.0)),
        );

    // Attachment section (visual only — actual DnD destination is in the main view
    // because COSMIC dialog overlays don't propagate drag_destinations to the compositor)
    let mut attach_col = widget::Column::new().spacing(6);
    let attach_label = if drag_hover {
        "Drop files to attach"
    } else {
        "Attach files"
    };
    attach_col =
        attach_col.push(widget::button::standard(attach_label).on_press(Message::ComposeAttach));
    if !attachments.is_empty() {
        for (i, att) in attachments.iter().enumerate() {
            let label = format!("{} ({})", att.filename, format_size(att.data.len()));
            let row = widget::Row::new()
                .spacing(8)
                .align_y(cosmic::iced::Alignment::Center)
                .push(widget::text::body(label))
                .push(
                    widget::button::destructive("Remove")
                        .on_press(Message::ComposeRemoveAttachment(i)),
                );
            attach_col = attach_col.push(row);
        }
    }
    controls = controls.push(attach_col);

    let send_label = if is_sending { "Sending..." } else { "Send" };
    let send_btn = if is_sending {
        widget::button::suggested(send_label)
    } else {
        widget::button::suggested(send_label).on_press(Message::ComposeSend)
    };

    let mut dialog = widget::dialog()
        .title(title)
        .control(controls)
        .primary_action(send_btn)
        // Close keeps the draft (saved here and in Drafts); Discard deletes it.
        .secondary_action(widget::button::standard("Close").on_press(Message::ComposeCancel))
        .tertiary_action(
            widget::button::destructive("Discard").on_press(Message::Draft(DraftMsg::Discard)),
        );

    if let Some(err) = error {
        dialog = dialog.body(err);
    }

    dialog.into()
}

/// Enter in a recipient field takes its first suggestion, if it has any.
fn choose_first(
    suggestions: &Suggestions,
    field: RecipientField,
) -> Option<impl Fn(String) -> Message + use<>> {
    (!suggestions.under(field).is_empty())
        .then_some(move |_| Message::Contacts(ContactsMsg::Chose(field, 0)))
}

/// The contacts matching what's typed in `field` (#179), one button each,
/// under it; nothing while there are none.
fn suggested<'a>(suggestions: &'a Suggestions, field: RecipientField) -> Element<'a, Message> {
    suggestions
        .under(field)
        .iter()
        .enumerate()
        .fold(widget::Column::new(), |column, (n, contact)| {
            column.push(
                widget::button::text(contact.recipient())
                    .on_press(Message::Contacts(ContactsMsg::Chose(field, n))),
            )
        })
        .into()
}
