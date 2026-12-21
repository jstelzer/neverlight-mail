//! The sorting rules' dialog (#339): what the accounts hold, then each rule
//! (its name, whose mail, its conditions and actions), core's problems, and
//! Save.

use cosmic::Element;
use cosmic::iced::{Alignment, Length};
use cosmic::widget;
use neverlight_mail_core::rules::{Action, Condition, Found, Rule, SenderCheck, Settled, Text};

use crate::app::Message;
use crate::app::rules::editor::{
    Edit, FIELDS, KINDS, RulesDialog, SaveState, Shift, TESTS, WHENS, field_index, text_of,
};
use crate::app::rules::{RulesMsg, SortingRules};

fn edit(e: Edit) -> Message {
    Message::Rules(RulesMsg::Edit(e))
}

/// The dialog; `label` names an account by its app id.
pub fn dialog<'a>(
    rules: &'a SortingRules,
    dialog: &'a RulesDialog,
    label: impl Fn(&str) -> String,
) -> Element<'a, Message> {
    let close = widget::button::standard("Close").on_press(Message::Rules(RulesMsg::Close));
    let mut head = widget::Column::new().spacing(8).push(widget::text::caption(
        "Rules sort new mail arriving in the Inbox, the same in every Neverlight Mail app, \
         but only while one of them is open. Mail they've sorted, or that you move back to \
         the Inbox, isn't sorted again.",
    ));
    for (account, why) in rules.failures() {
        head = head.push(widget::text::body(format!(
            "Couldn't look in {}: {why}",
            label(account)
        )));
    }
    let editable = match rules.settled() {
        Settled::NoRules => {
            head = head.push(
                widget::Row::new()
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .push(widget::text::body("Keep the rules in"))
                    .push(widget::dropdown(
                        &dialog.home_labels[..],
                        Some(dialog.new_home),
                        |i| edit(Edit::Home(i)),
                    )),
            );
            head = head.push(widget::text::caption(
                "A message in a folder named Neverlight there holds them. Deleting it deletes \
                 the rules.",
            ));
            true
        }
        Settled::Several(homes) => {
            let names: Vec<String> = homes.iter().map(|h| label(h)).collect();
            head = head.push(widget::text::body(format!(
                "More than one account holds sorting rules: {}. None of them run. Keep one: \
                 delete the message in the Neverlight folder of the others, in another mail app.",
                names.join(", ")
            )));
            false
        }
        Settled::Home(home, Found::Newer { .. }) => {
            head = head.push(widget::text::body(format!(
                "The rules in {} were saved by a newer Neverlight Mail. They don't run here, and \
                 this app can't change them: update it.",
                label(&home)
            )));
            false
        }
        Settled::Home(home, Found::Unreadable { why, .. }) => {
            head = head.push(widget::text::body(format!(
                "The rules in {} can't be read ({why}), so they don't run. Saving replaces them.",
                label(&home)
            )));
            true
        }
        Settled::Home(home, _) => {
            head = head.push(widget::text::caption(format!(
                "Kept in {}, in its Neverlight folder.",
                label(&home)
            )));
            true
        }
    };
    let mut out = widget::dialog().title("Sorting rules").control(head);
    if !editable {
        return out.secondary_action(close).into();
    }
    let mut list = widget::Column::new().spacing(16);
    for (r, rule) in dialog.draft.rules.iter().enumerate() {
        list = list.push(rule_view(dialog, r, rule));
    }
    list = list.push(widget::button::standard("Add rule").on_press(edit(Edit::AddRule)));
    let problems = neverlight_mail_core::rules::problem_lines(&dialog.draft);
    for line in &problems {
        list = list.push(widget::text::body(line.clone()));
    }
    out = out.control(widget::scrollable(list).height(Length::Fixed(420.0)));
    if let SaveState::Failed(why) = &dialog.saving {
        out = out.body(format!("Not saved: {why}"));
    }
    let saving = dialog.saving == SaveState::Saving;
    let can_save = dialog.edited() && problems.is_empty() && !saving;
    let save = widget::button::suggested(if saving { "Saving…" } else { "Save" })
        .on_press_maybe(can_save.then_some(Message::Rules(RulesMsg::Save)));
    let revert = widget::button::standard("Revert")
        .on_press_maybe((dialog.edited() && !saving).then_some(edit(Edit::Revert)));
    out.primary_action(save)
        .secondary_action(close)
        .tertiary_action(revert)
        .into()
}

fn rule_view<'a>(dialog: &'a RulesDialog, r: usize, rule: &'a Rule) -> Element<'a, Message> {
    let mut column = widget::Column::new().spacing(6).push(
        widget::Row::new()
            .spacing(8)
            .align_y(Alignment::Center)
            .push(
                widget::text_input("Name", &rule.name)
                    .on_input(move |name| edit(Edit::Name(r, name)))
                    .width(Length::Fill),
            )
            .push(widget::button::text("Up").on_press(edit(Edit::MoveRule(r, Shift::Up))))
            .push(widget::button::text("Down").on_press(edit(Edit::MoveRule(r, Shift::Down))))
            .push(widget::button::destructive("Delete").on_press(edit(Edit::RemoveRule(r)))),
    );
    column = column.push(
        widget::Row::new()
            .spacing(8)
            .align_y(Alignment::Center)
            .push(widget::text::body("For mail to"))
            .push(widget::dropdown(
                &dialog.scope_labels[..],
                dialog.scope_index(&rule.scope),
                move |i| edit(Edit::Scope(r, i)),
            ))
            .push(widget::dropdown(
                &WHENS[..],
                Some(usize::from(
                    rule.when == neverlight_mail_core::rules::When::Any,
                )),
                move |i| edit(Edit::When(r, i)),
            )),
    );
    for (c, condition) in rule.conditions.iter().enumerate() {
        column = column.push(condition_row(r, c, condition));
    }
    column =
        column.push(widget::button::text("Add condition").on_press(edit(Edit::AddCondition(r))));
    let folders = dialog.choice_for(&rule.scope);
    for (a, action) in rule.actions.iter().enumerate() {
        let mut row = widget::Row::new()
            .spacing(8)
            .align_y(Alignment::Center)
            .push(widget::dropdown(
                &KINDS[..],
                Some(kind_index(action)),
                move |k| edit(Edit::Kind(r, a, k)),
            ));
        if let Action::Move { mailbox } = action {
            row = match folders {
                Some(choice) => row.push(widget::dropdown(
                    &choice.folder_labels[..],
                    choice.folder_ids.iter().position(|id| id == mailbox),
                    move |f| edit(Edit::Folder(r, a, f)),
                )),
                None => row.push(widget::text::caption("Pick one account for the rule")),
            };
        }
        column = column.push(
            row.push(widget::space().width(cosmic::iced::Length::Fill))
                .push(widget::button::text("Remove").on_press(edit(Edit::RemoveAction(r, a)))),
        );
    }
    column
        .push(widget::button::text("Add action").on_press(edit(Edit::AddAction(r))))
        .into()
}

fn condition_row(r: usize, c: usize, condition: &Condition) -> Element<'_, Message> {
    let mut row = widget::Row::new()
        .spacing(8)
        .align_y(Alignment::Center)
        .push(widget::dropdown(
            &FIELDS[..],
            Some(field_index(condition)),
            move |f| edit(Edit::Field(r, c, f)),
        ));
    if let Some(text) = text_of(condition) {
        let test = usize::from(matches!(text, Text::Is(_)));
        row = row
            .push(widget::dropdown(&TESTS[..], Some(test), move |t| {
                edit(Edit::Test(r, c, t))
            }))
            .push(
                widget::text_input("Text", text.value())
                    .on_input(move |v| edit(Edit::Value(r, c, v)))
                    .width(Length::Fill),
            );
    }
    if let Condition::From { check, .. } = condition {
        row = row.push(
            widget::toggler(*check == SenderCheck::DmarcPass)
                .label("Verified (DMARC)".to_string())
                .on_toggle(move |on| edit(Edit::Verified(r, c, on))),
        );
    }
    row.push(widget::button::text("Remove").on_press(edit(Edit::RemoveCondition(r, c))))
        .into()
}

fn kind_index(action: &Action) -> usize {
    match action {
        Action::Move { .. } => 0,
        Action::MarkRead => 1,
        Action::Star => 2,
        Action::Stop => 3,
    }
}
