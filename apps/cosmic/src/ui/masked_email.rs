//! The Masked Email dialog (#177): the account's masked addresses, each
//! with what happens to its mail and buttons to change that; or, for an
//! account signed in before the app asked for Masked Email, the offer of a
//! new sign-in.

use cosmic::Element;
use cosmic::iced::Length;
use cosmic::widget;
use neverlight_mail_core::masked_email::{MaskedEmail, MaskedState};

use crate::app::Message;
use crate::app::masked_email::{MaskedDialog, MaskedEmails, MaskedMsg, rows, state_label};

pub fn dialog<'a>(
    label: &str,
    masked: &'a MaskedEmails,
    dialog: &'a MaskedDialog,
) -> Element<'a, Message> {
    let title = format!("Masked Email: {label}");
    let close = widget::button::standard("Close").on_press(Message::MaskedEmail(MaskedMsg::Close));
    let list = match masked {
        MaskedEmails::Known(list) if !list.is_empty() => list,
        MaskedEmails::SignInAgain => {
            return widget::dialog()
                .title(title)
                .body(
                    "This account signed in before the app asked for Masked Email. Sign in \
                     again with the browser to use it here; mail keeps working either way.",
                )
                .primary_action(widget::button::suggested("Sign in with browser").on_press(
                    Message::MaskedEmail(MaskedMsg::SignInAgain(dialog.account_id.clone())),
                ))
                .secondary_action(close)
                .into();
        }
        MaskedEmails::Known(_) => {
            return widget::dialog()
                .title(title)
                .body("No masked addresses yet. A password manager makes them as you sign up.")
                .secondary_action(close)
                .into();
        }
        MaskedEmails::Unknown | MaskedEmails::NotOffered => {
            return widget::dialog()
                .title(title)
                .body("This account's server, or its sign-in, doesn't offer Masked Email.")
                .secondary_action(close)
                .into();
        }
    };
    let mut column = widget::Column::new().spacing(8);
    for m in rows(list) {
        column = column.push(row(m, dialog));
    }
    let mut out = widget::dialog()
        .title(title)
        .control(widget::scrollable(column).height(Length::Fixed(360.0)))
        .secondary_action(close);
    if let Some(why) = dialog.error.as_deref() {
        out = out.body(why);
    }
    out.into()
}

fn row<'a>(m: &'a MaskedEmail, dialog: &MaskedDialog) -> Element<'a, Message> {
    let set = |state| Message::MaskedEmail(MaskedMsg::SetState(m.id.clone(), state));
    let busy = dialog.changing.is_some();
    // While a change is sent, the buttons wait.
    let enabled = |msg: Message| (!busy).then_some(msg);
    let what = widget::Column::new()
        .spacing(2)
        .push(
            widget::text::body(m.site().unwrap_or("No site given")).font(cosmic::iced::Font {
                weight: cosmic::iced::font::Weight::Bold,
                ..Default::default()
            }),
        )
        .push(widget::text::caption(&m.email))
        .push(widget::text::caption(
            match dialog.changing.as_deref() == Some(m.id.as_str()) {
                true => "Saving…",
                false => state_label(m.state),
            },
        ))
        .width(Length::Fill);
    let mut actions = widget::Row::new().spacing(8);
    if dialog.confirm_delete.as_deref() == Some(m.id.as_str()) {
        actions = actions
            .push(widget::text::caption("Its mail will bounce."))
            .push(
                widget::button::destructive("Delete")
                    .on_press_maybe(enabled(set(MaskedState::Deleted))),
            )
            .push(
                widget::button::standard("Keep")
                    .on_press_maybe(enabled(Message::MaskedEmail(MaskedMsg::KeepIt))),
            );
    } else {
        actions = match m.state {
            MaskedState::Enabled | MaskedState::Pending => actions.push(
                widget::button::standard("Disable")
                    .on_press_maybe(enabled(set(MaskedState::Disabled))),
            ),
            MaskedState::Disabled | MaskedState::Deleted => actions.push(
                widget::button::standard("Enable")
                    .on_press_maybe(enabled(set(MaskedState::Enabled))),
            ),
        };
        if m.state != MaskedState::Deleted {
            actions = actions.push(widget::button::text("Delete…").on_press_maybe(enabled(
                Message::MaskedEmail(MaskedMsg::ConfirmDelete(m.id.clone())),
            )));
        }
    }
    let line = widget::Row::new()
        .spacing(12)
        .align_y(cosmic::iced::Alignment::Center)
        .push(what)
        .push(actions);
    let highlighted = dialog.highlight.as_deref() == Some(m.id.as_str());
    let container = widget::container(line).padding([6, 10]).width(Length::Fill);
    match highlighted {
        true => container.class(cosmic::style::Container::Card).into(),
        false => container.into(),
    }
}
