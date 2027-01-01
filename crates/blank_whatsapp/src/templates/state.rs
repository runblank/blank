//! How a template stands at Meta, and for how long Meta keeps it so.

const HOUR: i64 = 60 * 60;
const DAY: i64 = 24 * HOUR;

/// How long a template can't be sent after Meta paused it the first and the second time. After
/// the third time it is disabled.
pub const FIRST_PAUSE: i64 = 3 * HOUR;
pub const SECOND_PAUSE: i64 = 6 * HOUR;

/// How long an archived template stays before Meta deletes it.
pub const ARCHIVED_FOR: i64 = 28 * DAY;

/// How long nobody can use the name of a deleted template.
pub const NAME_TAKEN_FOR: i64 = 30 * DAY;

/// An active template can be edited once in the shorter time, and so often in the longer one.
const ONE_EDIT_IN: i64 = DAY;
const EDITS_IN: i64 = 30 * DAY;
pub const MOST_EDITS: usize = 10;

/// Why Meta pauses a template.
pub const PAUSED_BECAUSE: &str = "people reported it or didn't read it";

/// How a template stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemplateState {
    /// Meta hasn't seen it.
    Draft,
    InReview,
    Active,
    Paused,
    Disabled,
    Rejected,
    Archived,
}

impl TemplateState {
    /// The state as it is kept.
    pub fn name(self) -> &'static str {
        match self {
            TemplateState::Draft => "draft",
            TemplateState::InReview => "in review",
            TemplateState::Active => "active",
            TemplateState::Paused => "paused",
            TemplateState::Disabled => "disabled",
            TemplateState::Rejected => "rejected",
            TemplateState::Archived => "archived",
        }
    }

    /// The state with this name.
    pub fn of(name: &str) -> TemplateState {
        [
            TemplateState::InReview,
            TemplateState::Active,
            TemplateState::Paused,
            TemplateState::Disabled,
            TemplateState::Rejected,
            TemplateState::Archived,
        ]
        .into_iter()
        .find(|state| state.name() == name)
        .unwrap_or(TemplateState::Draft)
    }

    /// Reads Meta's word for it. Nothing for a template that is gone.
    pub fn read(status: &str) -> Option<TemplateState> {
        match status {
            "APPROVED" => Some(TemplateState::Active),
            "PENDING" | "IN_APPEAL" => Some(TemplateState::InReview),
            "REJECTED" => Some(TemplateState::Rejected),
            "PAUSED" | "LIMIT_EXCEEDED" => Some(TemplateState::Paused),
            "DISABLED" => Some(TemplateState::Disabled),
            "ARCHIVED" => Some(TemplateState::Archived),
            _ => None,
        }
    }
}

/// Why Meta rejected a template, in Meta's words: its code for it and what it says besides.
pub(super) fn rejected_because(code: &str, words: &str) -> Option<String> {
    if matches!(code, "" | "NONE") {
        return None;
    }
    let code = code.to_lowercase().replace('_', " ");
    let words = words.trim();
    let space = if words.is_empty() { "" } else { " " };
    Some(format!("Reason from Meta: {code}.{space}{words}"))
}

/// From when on a template can be edited again. `edits` are the moments Meta counted, in any
/// order, and only for a template that was active then.
pub fn editable_again(edits: &[i64], now: i64) -> Option<i64> {
    let mut edits: Vec<i64> = edits.to_vec();
    edits.sort_unstable_by(|one, other| other.cmp(one));
    let day = edits.first().map(|last| last + ONE_EDIT_IN);
    // Once this edit is too old to count, there is room for one more.
    let month = edits.get(MOST_EDITS - 1).map(|edit| edit + EDITS_IN);
    day.max(month).filter(|until| *until > now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_edit_a_day_and_ten_in_thirty() {
        let now = 1_800_000_000;
        assert_eq!(editable_again(&[], now), None);
        assert_eq!(editable_again(&[now - DAY], now), None);
        assert_eq!(editable_again(&[now - HOUR], now), Some(now + 23 * HOUR));
        let edits: Vec<i64> = (1..=10).map(|day| now - 2 * day * DAY).collect();
        assert_eq!(editable_again(&edits, now), Some(now + 10 * DAY));
        assert_eq!(editable_again(&edits[..9], now), None);
        let old: Vec<i64> = (1..=10).map(|day| now - 4 * day * DAY).collect();
        assert_eq!(editable_again(&old, now), None);
    }
}
