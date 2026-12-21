//! The sorting rules' panel (`S`, #339): where they're kept (or why none
//! run), then the list of rules or one rule's rows, core's problems, and
//! what the last key or save said.

use neverlight_mail_core::rules::{
    self, Action, Condition, Field, Found, Kind, Rule, SenderCheck, Settled, Test, WHEN_LABELS,
};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::app::App;
use crate::app::rules::{
    Ask as RulesAsk, PanelStep as RulesStep, Place as RulesPlace, Row as RuleRow, RulesPanel,
    rows as rule_rows,
};

const LIST_KEYS: &str =
    " Enter open · n new · x delete · J/K move · a account · u undo · Ctrl-S save · Esc close ";
const RULE_KEYS: &str =
    " Enter type/add · ←→ change · t is/contains · v verified · f folder · x remove · Esc back ";

pub(super) fn render(frame: &mut Frame, app: &App, panel: &RulesPanel, area: Rect) {
    let popup = super::centered_rect(80, 80, area);
    frame.render_widget(Clear, popup);
    let mut lines = head(app, panel);
    lines.push(Line::from(""));
    let title = match panel.step {
        RulesStep::Loading => {
            lines.push(Line::from("Reading the accounts' folders…"));
            " Sorting rules (Esc closes) ".to_string()
        }
        _ => match panel.place {
            RulesPlace::List(at) => {
                list(panel, at, &mut lines);
                LIST_KEYS.to_string()
            }
            RulesPlace::Rule { rule, row } => {
                if let Some(r) = panel.draft.rules.get(rule) {
                    rule_lines(panel, r, row, &mut lines);
                }
                RULE_KEYS.to_string()
            }
        },
    };
    let problems = rules::problem_lines(&panel.draft);
    if !problems.is_empty() {
        lines.push(Line::from(""));
        for problem in problems {
            lines.push(Line::styled(problem, Style::default().fg(Color::Yellow)));
        }
    }
    let note = match (&panel.step, panel.ask, &panel.error) {
        (RulesStep::Saving, ..) => Some(("Saving…".to_string(), Color::Cyan)),
        (_, RulesAsk::Delete(_), _) => Some(("x again deletes the rule".to_string(), Color::Red)),
        (_, RulesAsk::Discard, _) => {
            Some(("Esc again discards your changes".to_string(), Color::Red))
        }
        (_, _, Some(error)) => Some((error.clone(), Color::Red)),
        _ => None,
    };
    if let Some((note, color)) = note {
        lines.push(Line::from(""));
        lines.push(Line::styled(note, Style::default().fg(color)));
    }
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    let text = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .block(block);
    frame.render_widget(text, popup);
}

/// What the rules are for, where they're kept, and why none run.
fn head(app: &App, panel: &RulesPanel) -> Vec<Line<'static>> {
    let label = |id: &str| {
        app.accounts
            .iter()
            .find(|a| a.config.id == id)
            .map_or_else(|| id.to_string(), |a| a.config.label.clone())
    };
    let mut lines =
        vec![Line::from(
        "Rules sort new mail arriving in the Inbox, the same in every Neverlight Mail app, but \
         only while one of them is open. Mail they've sorted, or that you move back to the \
         Inbox, isn't sorted again.",
    )
    .dim()];
    for (account, why) in app.rules.looks.failures() {
        lines.push(Line::from(format!(
            "Couldn't look in {}: {why}",
            label(account)
        )));
    }
    lines.push(match app.rules.looks.settled() {
        Settled::NoRules => {
            let home = panel
                .choices
                .get(panel.new_home)
                .map_or_else(|| "no account".to_string(), |c| c.label.clone());
            Line::from(format!(
                "Kept in {home} once saved (a changes it), in a message in a folder named \
                 Neverlight. Deleting it deletes the rules."
            ))
        }
        Settled::Several(homes) => {
            let names: Vec<String> = homes.iter().map(|h| label(h)).collect();
            Line::styled(
                format!(
                    "More than one account holds sorting rules: {}. None of them run. Keep \
                     one: delete the message in the Neverlight folder of the others, in another \
                     mail app.",
                    names.join(", ")
                ),
                Style::default().fg(Color::Red),
            )
        }
        Settled::Home(home, Found::Newer { .. }) => Line::styled(
            format!(
                "The rules in {} were saved by a newer Neverlight Mail. They don't run here, \
                 and this app can't change them: update it.",
                label(&home)
            ),
            Style::default().fg(Color::Red),
        ),
        Settled::Home(home, Found::Unreadable { why, .. }) => Line::styled(
            format!(
                "The rules in {} can't be read ({why}), so they don't run. Saving replaces them.",
                label(&home)
            ),
            Style::default().fg(Color::Yellow),
        ),
        Settled::Home(home, _) => Line::from(format!(
            "Kept in {}, in its Neverlight folder.",
            label(&home)
        )),
    });
    lines
}

fn list(panel: &RulesPanel, at: usize, lines: &mut Vec<Line<'static>>) {
    if panel.draft.rules.is_empty() {
        lines.push(Line::from("No rules yet: n adds one."));
        return;
    }
    for (i, rule) in panel.draft.rules.iter().enumerate() {
        let text = format!(
            "{}. {} ({}): {}",
            i + 1,
            rule.name,
            panel.scope_label(&rule.scope),
            actions_summary(panel, rule)
        );
        lines.push(selected(text, i == at));
    }
}

fn actions_summary(panel: &RulesPanel, rule: &Rule) -> String {
    let parts: Vec<String> = rule
        .actions
        .iter()
        .map(|a| action_text(panel, rule, a))
        .collect();
    if parts.is_empty() {
        "does nothing".into()
    } else {
        parts.join(", ")
    }
}

fn action_text(panel: &RulesPanel, rule: &Rule, action: &Action) -> String {
    let kind = Kind::of(action).label();
    let Action::Move { mailbox } = action else {
        return kind.to_string();
    };
    let folder = panel
        .choice_for(&rule.scope)
        .and_then(|c| c.folders.iter().find(|(id, _)| id == mailbox))
        .map(|(_, path)| path.clone());
    match (folder, mailbox.is_empty()) {
        (Some(path), _) => format!("{kind} {path}"),
        (None, true) => format!("{kind} (f picks a folder)"),
        (None, false) => format!("{kind} a folder not listed here"),
    }
}

fn condition_text(condition: &Condition) -> String {
    let field = Field::of(condition).label();
    let Some(text) = rules::text_of(condition) else {
        return format!("If {field}");
    };
    let verified = match condition {
        Condition::From {
            check: SenderCheck::DmarcPass,
            ..
        } => " (sender verified)",
        _ => "",
    };
    format!(
        "If {field} {} \"{}\"{verified}",
        Test::of(text).label(),
        text.value()
    )
}

fn rule_lines(panel: &RulesPanel, rule: &Rule, at: usize, lines: &mut Vec<Line<'static>>) {
    let typing = |shown: String, row: usize| match (&panel.typing, row == at) {
        (Some(text), true) => format!("{text}▏"),
        _ => shown,
    };
    for (i, row) in rule_rows(rule).into_iter().enumerate() {
        let text = match row {
            RuleRow::Name => format!("Name: {}", typing(rule.name.clone(), i)),
            RuleRow::Scope => format!("For: {}", panel.scope_label(&rule.scope)),
            RuleRow::When => {
                let when = WHEN_LABELS
                    .iter()
                    .find(|(w, _)| *w == rule.when)
                    .map_or("", |(_, label)| label);
                format!("When: {when}")
            }
            RuleRow::Condition(c) => match (&panel.typing, i == at) {
                (Some(text), true) => {
                    format!("  {} {text}▏", Field::of(&rule.conditions[c]).label())
                }
                _ => format!("  {}", condition_text(&rule.conditions[c])),
            },
            RuleRow::AddCondition => "  + Add condition".into(),
            RuleRow::Action(a) => format!("  Then: {}", action_text(panel, rule, &rule.actions[a])),
            RuleRow::AddAction => "  + Add action".into(),
        };
        lines.push(selected(text, i == at));
    }
}

fn selected(text: String, on: bool) -> Line<'static> {
    if on {
        Line::styled(format!("> {text}"), Style::default().fg(Color::Cyan).bold())
    } else {
        Line::from(format!("  {text}"))
    }
}
