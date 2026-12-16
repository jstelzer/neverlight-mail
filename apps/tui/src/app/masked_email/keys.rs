//! What a key in the Masked Email list does: move, make a new address,
//! edit one, or change its state (a delete asks first).

use crossterm::event::KeyCode;
use neverlight_mail_core::masked_email::{MaskedEmail, MaskedState};

/// What a key in the panel does.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Decision {
    Close,
    Select(String),
    /// `n`: type a new address.
    New,
    /// Enter: edit the selected address's site and note.
    Edit(String),
    /// `x` once: ask before deleting.
    Confirm {
        id: String,
        email: String,
    },
    Already {
        email: String,
        state: MaskedState,
    },
    Change {
        id: String,
        email: String,
        state: MaskedState,
    },
    Nothing,
}

/// `code` in the panel showing `rows`, with `selected` highlighted and
/// `confirming` waiting for a second `x`. Any other key cancels a delete.
pub(super) fn decide(
    code: KeyCode,
    rows: &[&MaskedEmail],
    selected: Option<&str>,
    confirming: Option<&str>,
) -> Decision {
    let at = selected
        .and_then(|id| rows.iter().position(|m| m.id == id))
        .unwrap_or(0);
    let select = |i: usize| {
        rows.get(i)
            .map_or(Decision::Nothing, |m| Decision::Select(m.id.clone()))
    };
    let state = match code {
        KeyCode::Esc | KeyCode::Char('q') => return Decision::Close,
        KeyCode::Down | KeyCode::Char('j') => {
            return select((at + 1).min(rows.len().saturating_sub(1)));
        }
        KeyCode::Up | KeyCode::Char('k') => return select(at.saturating_sub(1)),
        KeyCode::Char('n') => return Decision::New,
        KeyCode::Enter => {
            return rows
                .get(at)
                .map_or(Decision::Nothing, |m| Decision::Edit(m.id.clone()));
        }
        KeyCode::Char('d') => MaskedState::Disabled,
        KeyCode::Char('e') => MaskedState::Enabled,
        KeyCode::Char('x') => MaskedState::Deleted,
        _ => return Decision::Nothing,
    };
    let Some(m) = rows.get(at) else {
        return Decision::Nothing;
    };
    let (id, email) = (m.id.clone(), m.email.clone());
    if m.state == state {
        return Decision::Already { email, state };
    }
    if state == MaskedState::Deleted && confirming != Some(m.id.as_str()) {
        return Decision::Confirm { id, email };
    }
    Decision::Change { id, email, state }
}
