//! The columns of the list of flows, and what stands in them.

use blank_protocol::whatsapp::{FlowLine, FlowState};
use blank_theme::ActiveTheme;
use gpui::{AnyElement, App, Div, FontWeight, SharedString, div, prelude::*};

use super::{find_place::EDITED, list::FlowList};
use crate::whatsapp::parts::{
    ColumnWidth, FilterValue, StateMark, StateTone, TableColumn, When, amount::count, found,
};

/// What stands in place of a list when the answers are saved in none.
pub(super) const ONLY_IN_CHAT: &str = "Only in the chat";

/// The ways a flow can stand, in the order they are offered.
const STATES: [FlowState; 5] = [
    FlowState::Published,
    FlowState::SlowedDown,
    FlowState::Stopped,
    FlowState::Draft,
    FlowState::Deprecated,
];

/// The columns. With a side panel beside the list there is only room for some.
pub(super) fn columns(beside: bool) -> Vec<TableColumn> {
    use ColumnWidth::{Fixed, Share};
    let name = |share| TableColumn::new("name", "Flow name", Share(share)).at_least(170.0);
    let state = |width| TableColumn::new("state", "Status", Fixed(width));
    let saved_in = |width| TableColumn::new("answers_go_to", "Answers saved in", width);
    let number = |key, title, width| TableColumn::new(key, title, Fixed(width)).number();
    if beside {
        return vec![
            name(1.0),
            state(96.0).goes(7),
            saved_in(Fixed(112.0)).goes(3),
            number("sent", "Sent", 56.0).goes(5),
            number("answered", "Answered", 66.0).goes(6),
            number(EDITED, "Last edited", 88.0).goes(4),
        ];
    }
    vec![
        name(1.4),
        state(104.0),
        number("questions", "Questions", 72.0).goes(1),
        saved_in(Share(1.0)).at_least(110.0).goes(3),
        number("sent", "Sent", 62.0),
        number("answered", "Answered", 72.0),
        number("rate", "Rate", 48.0).goes(2),
        number(EDITED, "Last edited", 88.0).goes(4),
    ]
}

/// How a flow stands, as a mark.
pub(super) fn state_mark(state: FlowState) -> StateMark {
    let tone = match state {
        FlowState::Published => StateTone::Good,
        FlowState::SlowedDown => StateTone::Attention,
        FlowState::Stopped => StateTone::Bad,
        FlowState::Draft | FlowState::Deprecated => StateTone::Still,
    };
    StateMark::new(tone, state_name(state))
}

fn state_name(state: FlowState) -> &'static str {
    match state {
        FlowState::Published => "Published",
        FlowState::SlowedDown => "Slowed down",
        FlowState::Stopped => "Stopped",
        FlowState::Draft => "Draft",
        FlowState::Deprecated => "Deprecated",
    }
}

/// The words for a value of the filter `key`.
pub(super) fn value_name(key: &str, value: &str) -> SharedString {
    let state = STATES.into_iter().map(state_name);
    let mut state = state.filter(|name| name.to_lowercase() == value);
    match key {
        "state" => state.next().map_or(value.to_string().into(), Into::into),
        _ if value.is_empty() => ONLY_IN_CHAT.into(),
        _ => value.to_string().into(),
    }
}

/// Puts the values of the filter `key` in the order they are offered in.
pub(super) fn put_in_order(key: &str, values: &mut [FilterValue]) {
    if key == "state" {
        let place = |value: &FilterValue| {
            let mut states = STATES.iter();
            states.position(|state| value.words == state_name(*state))
        };
        values.sort_by_key(place);
    }
}

/// How many of a hundred answered.
fn rate(line: &FlowLine) -> u64 {
    let sent = line.sent.max(1);
    (line.answered * 100 + sent / 2) / sent
}

impl FlowList {
    /// The cells of a row, one for each of the [`columns`].
    pub(super) fn cells(&self, row: usize, cx: &App) -> Vec<AnyElement> {
        let Some(line) = self.rows.get(row) else {
            return Vec::new();
        };
        let soft = cx.theme().colors.soft;
        let words = |words: String| div().child(words);
        let quiet = |words: String| div().text_color(soft).child(words);
        // A flow that never went out has no numbers yet.
        let number = |words: String| if line.sent > 0 { words } else { String::new() };
        let search = self.find.read(cx).words(cx);
        let name = div().truncate().font_weight(FontWeight(550.0)).child(found(
            line.name.clone(),
            search,
            cx,
        ));
        let saved_in = line.answers_go_to.as_deref().unwrap_or(ONLY_IN_CHAT);
        let saved_in = div().truncate().child(saved_in.to_string());
        let sent = words(number(count(line.sent)));
        let answered = words(number(count(line.answered)));
        let edited = quiet(When::at(line.edited_at).date());
        let state = div().child(state_mark(line.state));
        let cells = if self.beside.is_some() {
            vec![name, state, saved_in, sent, answered, edited]
        } else {
            let questions = words(line.questions.to_string());
            let rate = quiet(number(format!("{}%", rate(line))));
            vec![
                name, state, questions, saved_in, sent, answered, rate, edited,
            ]
        };
        cells.into_iter().map(Div::into_any_element).collect()
    }
}
