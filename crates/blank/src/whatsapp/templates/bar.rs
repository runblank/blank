//! The line over the list of templates: the search field, the filters and how many there are.

use blank_protocol::whatsapp::TemplateState;
use gpui::{Context, Div, SharedString, Window, prelude::*};

use super::{list::TemplateList, rows::state_name};
use crate::whatsapp::parts::{Filter, FilterValue, amount::count, filter_bar, list_count};

/// The room the line needs without how many there are.
const LINE: f32 = 695.0;

/// The order in which Meta's categories and the ways a template can stand are offered.
const CATEGORIES: [&str; 3] = ["Marketing", "Utility", "Authentication"];
const STATES: [TemplateState; 7] = [
    TemplateState::Active,
    TemplateState::InReview,
    TemplateState::Rejected,
    TemplateState::Paused,
    TemplateState::Disabled,
    TemplateState::Archived,
    TemplateState::Draft,
];

pub(super) fn filters_offered() -> Vec<Filter> {
    vec![
        Filter::values("category", "Category"),
        Filter::values("language", "Language"),
        Filter::values("state", "Status"),
        Filter::days("edited_at", "Last edited"),
        Filter::values("kind", "Type"),
    ]
}

/// The words for a value of the filter `key`.
pub(super) fn value_name(key: &str, value: &str) -> SharedString {
    let state = STATES.into_iter().map(state_name);
    let state = state.into_iter().find(|name| name.to_lowercase() == value);
    match state.filter(|_| key == "state") {
        Some(name) => name.into(),
        None => value.to_string().into(),
    }
}

/// Puts the values of the filter `key` in the order they are offered in.
pub(super) fn put_in_order(key: &str, values: &mut [FilterValue]) {
    let place = |value: &FilterValue| match key {
        "category" => CATEGORIES.iter().position(|name| value.words == *name),
        "state" => (STATES.iter()).position(|state| value.words == state_name(*state)),
        _ => None,
    };
    values.sort_by(|one, other| {
        let (here, there) = (place(one), place(other));
        here.cmp(&there).then_with(|| one.words.cmp(&other.words))
    });
}

impl TemplateList {
    pub(super) fn bar(&self, window: &Window, cx: &Context<Self>) -> Div {
        // The line with the pages says it too.
        let shown = self.pages.read(cx).is_shown();
        let known = self.known.filter(|_| !shown);
        let words = known.map(|known| match known.total == known.all {
            true if known.all == 1 => "1 template".to_string(),
            true => format!("{} templates", count(known.all)),
            false => format!("{} of {}", count(known.total), count(known.all)),
        });
        let find = vec![self.find.clone().into_any_element()];
        let words = words.map(|words| list_count(words, cx));
        let room = self.table.read(cx).width(window);
        filter_bar(find, &self.filters, words, room, LINE)
    }
}
