//! The list at the left of Today and of the scheduled actions.

use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, sizes::CORNER_CONTROL};
use gpui::{
    AnyElement, App, Div, ElementId, FontWeight, SharedString, Stateful, div, prelude::*, px,
};

/// How wide the list is in a view that is `room` wide.
pub fn side_width(room: f32) -> f32 {
    if room >= 900.0 { 318.0 } else { 264.0 }
}

/// How large the mark before a name is.
pub const ROW_MARK: f32 = 13.0;

/// The title over a group of rows.
pub fn group_title(title: &'static str, cx: &App) -> Div {
    div()
        .pt(px(14.0))
        .pb(px(5.0))
        .pl(px(10.0))
        .text_meta()
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.theme().colors.soft)
        .child(title)
}

/// One row: its name with a mark before it and a figure at its right, and a quiet line.
pub struct SideRow {
    pub id: ElementId,
    pub name: SharedString,
    pub mark: Option<AnyElement>,
    pub amount: Option<SharedString>,
    pub meta: SharedString,
    /// Whether it is the row that is opened.
    pub picked: bool,
    /// Whether a line stands between it and the next one.
    pub ruled: bool,
}

impl SideRow {
    /// Draws the row. `below` stands under the quiet line.
    pub fn draw(self, below: Option<AnyElement>, cx: &App) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let name = div()
            .min_w_0()
            .truncate()
            .text_name()
            .text_color(colors.ink)
            .child(self.name);
        let first_line = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(7.0))
                    .children(self.mark)
                    .child(name),
            )
            .children(self.amount.map(|amount| {
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_body()
                    .text_color(colors.ink)
                    .child(amount)
            }));
        let quiet = if self.picked {
            colors.soft_on
        } else {
            colors.soft
        };
        div()
            .id(self.id)
            .flex()
            .flex_col()
            .pt(px(7.0))
            .pb(px(if self.ruled { 7.0 } else { 8.0 }))
            .px(px(10.0))
            .cursor_pointer()
            .when(self.ruled, |row| row.border_b_1().border_color(colors.line))
            .map(|row| match self.picked {
                true => row.bg(colors.pick).rounded(px(CORNER_CONTROL)),
                false => row.hover(move |style| style.bg(colors.hover)),
            })
            .child(first_line)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_body()
                    .text_color(quiet)
                    .child(self.meta),
            )
            .children(below)
    }
}
