//! The columns of a table: how wide each is, and the line with their names.

use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, icons};
use gpui::{App, Div, SharedString, div, prelude::*, px, relative, svg};

/// The room between two columns.
pub(super) const GAP: f32 = 16.0;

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
    /// The narrowest a share gets.
    least: f32,
    /// When the column goes in a room too narrow for all of them, the lowest first.
    goes: Option<u8>,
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
            least: 0.0,
            goes: None,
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

    /// Keeps a share from getting narrower than this.
    pub fn at_least(mut self, width: f32) -> Self {
        self.least = width;
        self
    }

    /// Leaves the column out where the room is too narrow for all of them. The one with the
    /// lowest number goes first.
    pub fn goes(mut self, turn: u8) -> Self {
        self.goes = Some(turn);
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

/// The columns that find room in `width`, which holds the room at the `sides` too. `None`
/// stands for one that is left out. Something always takes the room that is left.
pub fn columns_in(
    columns: &[TableColumn],
    width: f32,
    sides: (f32, f32),
) -> Vec<Option<TableColumn>> {
    let mut shown: Vec<_> = columns.iter().cloned().map(Some).collect();
    let taken = |shown: &[Option<TableColumn>]| {
        let each = shown.iter().flatten().map(|column| match column.width {
            ColumnWidth::Fixed(width) => width + GAP,
            ColumnWidth::Share(_) => column.least + GAP,
        });
        sides.0 + sides.1 - GAP + each.sum::<f32>()
    };
    while taken(&shown) > width {
        let next = shown.iter_mut().filter(|one| {
            let column = one.as_ref();
            column.is_some_and(|column| column.goes.is_some())
        });
        match next.min_by_key(|one| one.as_ref().and_then(|column| column.goes)) {
            Some(next) => *next = None,
            None => break,
        }
    }
    let shares = |column: &TableColumn| matches!(column.width, ColumnWidth::Share(_));
    if !shown.iter().flatten().any(shares)
        && let Some(first) = shown.iter_mut().flatten().next()
    {
        first.width = ColumnWidth::Share(1.0);
    }
    shown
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
            .flex_basis(relative(0.0))
            .min_w(px(column.least)),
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
