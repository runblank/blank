//! The line over a long list: its search field, a row of choices, the filters, and at the
//! right how many there are.

use blank_theme::ActiveTheme;
use blank_ui::{Segmented, TextStyles};
use gpui::{AnyElement, App, Div, Entity, SharedString, div, prelude::*, px};

use super::filter_row::FilterRow;

/// The room that how many there are takes on the line.
const COUNT: f32 = 96.0;

/// The line over a list under the tabs. Add the search field, the choices and the filters as
/// children, and [`list_count`] last.
pub fn list_bar() -> Div {
    div()
        .flex()
        .flex_none()
        .items_start()
        .gap(px(8.0))
        .pt(px(10.0))
        .pb(px(10.0))
        .pl(px(26.0))
        .pr(px(20.0))
}

/// A row of choices on the line. Where the line is narrower than it, it scrolls sideways.
pub fn bar_choices(choices: &Entity<Segmented>) -> AnyElement {
    div()
        .id("bar-choices")
        .flex()
        .flex_none()
        .max_w_full()
        .overflow_x_scroll()
        .child(div().flex_none().child(choices.clone()))
        .into_any_element()
}

/// The same with filters in it: what comes `first` on the line, the filters, and `count` at the
/// right. `needs` is the room all of it takes without the count while the search field is at
/// its narrowest. In a smaller `room` the filters get a line of their own.
pub fn filter_bar(
    first: Vec<AnyElement>,
    filters: &Entity<FilterRow>,
    count: Option<Div>,
    room: f32,
    needs: f32,
) -> Div {
    let needs = needs + count.as_ref().map_or(0.0, |_| COUNT);
    let filters = div().flex().min_w_0().child(filters.clone());
    let bar = list_bar().children(first);
    match room < needs {
        true => bar.flex_wrap().children(count).child(filters.w_full()),
        false => bar.child(filters).children(count),
    }
}

/// How many the list has, such as `46 campaigns`. Leave it away while the line with the pages
/// is shown: that one says it too.
pub fn list_count(words: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex_none()
        .ml_auto()
        .whitespace_nowrap()
        .text_body()
        .line_height(px(28.0))
        .text_color(cx.theme().colors.soft)
        .child(words.into())
}
