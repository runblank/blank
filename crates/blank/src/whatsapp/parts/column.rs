//! The columns of a table: how wide each is, and the line with their names.

use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, icons};
use gpui::{App, Div, SharedString, div, prelude::*, px, relative, svg};

/// The room between two columns.
const GAP: f32 = 16.0;

/// How wide a column is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColumnWidth {
    /// As many pixels.
    Fixed(f32),
    /// A share of what the fixed columns leave.
    Share(f32),
}

/// One column of a [`super::Table`].
#[derive(Clone, Debug, PartialEq)]
pub struct TableColumn {
    pub key: SharedString,
    pub title: SharedString,
    width: ColumnWidth,
    pub right: bool,
    pub falls_first: bool,
    pub sorts: bool,
}

impl TableColumn {
    /// A column that sorts under `key` and says `title`.
    pub fn new(
        key: impl Into<SharedString>,
        title: impl Into<SharedString>,
        width: ColumnWidth,
    ) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            width,
            right: false,
            falls_first: false,
            sorts: true,
        }
    }

    /// A column of numbers or dates: at the right, and the highest first when it is sorted.
    pub fn number(mut self) -> Self {
        self.right = true;
        self.falls_first = true;
        self
    }

    /// Puts what the column holds at its right, without changing how it sorts.
    pub fn at_right(mut self) -> Self {
        self.right = true;
        self
    }

    /// A column that can't be sorted, such as one with a tick box or a button.
    pub fn without_order(mut self) -> Self {
        self.sorts = false;
        self
    }
}

/// Which column the rows are in order of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableOrder {
    pub key: SharedString,
    /// Whether the highest, or the newest, comes first.
    pub falls: bool,
}

/// The line that holds cells: the room at its left and its right, and between its columns.
pub fn cells_line((left, right): (f32, f32)) -> Div {
    div()
        .flex()
        .items_center()
        .w_full()
        .gap(px(GAP))
        .pl(px(left))
        .pr(px(right))
}

/// The box of one cell, as wide as its column. Words that don't fit end in dots.
pub fn cell(column: &TableColumn) -> Div {
    let cell = div().min_w_0().truncate();
    let cell = match column.width {
        ColumnWidth::Fixed(width) => cell.flex_none().w(px(width)),
        ColumnWidth::Share(share) => cell
            .flex_grow(share)
            .flex_shrink(1.0)
            .flex_basis(relative(0.0)),
    };
    if column.right {
        cell.text_right()
    } else {
        cell
    }
}

/// The name of a column, with an arrow when the rows are in its order.
pub fn column_name(column: &TableColumn, order: Option<&TableOrder>, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let arrow = order
        .filter(|order| order.key == column.key)
        .map(|order| match order.falls {
            true => icons::ARROW_DOWN,
            false => icons::ARROW_UP,
        });
    div()
        .flex()
        .items_center()
        .gap(px(3.0))
        .text_meta()
        .whitespace_nowrap()
        .text_color(colors.soft)
        .when(column.right, |this| this.justify_end())
        .child(column.title.clone())
        .children(arrow.map(|icon| {
            svg()
                .data(icon)
                .flex_none()
                .size(px(12.0))
                .text_color(colors.ink)
        }))
}
