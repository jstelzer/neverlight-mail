//! The address book dialog (#179): a search field, then each contact's
//! name and address with Write.

use cosmic::Element;
use cosmic::iced::{Alignment, Length};
use cosmic::widget;

use crate::app::contacts::book::search_id;
use crate::app::{BookDialog, ContactsMsg, Message};

pub fn dialog<'a>(label: &str, book: &'a BookDialog) -> Element<'a, Message> {
    let search = widget::text_input("Search names and addresses", &book.filter)
        .id(search_id())
        .on_input(|v| Message::Contacts(ContactsMsg::BookFilter(v)));
    let mut column = widget::Column::new().spacing(8);
    match book.shown() {
        None => column = column.push(widget::text::body("Loading…")),
        Some(shown) if shown.is_empty() => {
            let empty = match book.filter.trim().is_empty() {
                true => "No contacts in this account's address books.",
                false => "No contact matches.",
            };
            column = column.push(widget::text::body(empty));
        }
        Some(shown) => {
            for contact in shown {
                let who = match contact.name.is_empty() {
                    true => widget::Column::new().push(widget::text::body(&contact.email)),
                    false => widget::Column::new()
                        .push(widget::text::body(&contact.name))
                        .push(widget::text::caption(&contact.email)),
                };
                column = column.push(
                    widget::Row::new()
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .push(who.width(Length::Fill))
                        .push(
                            widget::button::standard("Write")
                                .on_press(Message::Contacts(ContactsMsg::Write(contact.clone()))),
                        ),
                );
            }
        }
    }
    widget::dialog()
        .title(format!("Contacts: {label}"))
        .control(search)
        .control(widget::scrollable(column).height(Length::Fixed(360.0)))
        .secondary_action(
            widget::button::standard("Close").on_press(Message::Contacts(ContactsMsg::CloseBook)),
        )
        .into()
}
