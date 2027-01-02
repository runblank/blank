//! A long list as a table: columns that sort, one marked row, and only the rows of one page.

use std::rc::Rc;

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{
    AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Render,
    ScrollStrategy, SharedString, UniformListScrollHandle, Window, div, prelude::*, px,
    uniform_list,
};

use super::{
    column::{GAP, TableColumn, TableOrder, cell, cells_line, column_name, columns_in},
    tick::{TICK, Tick, tick_box},
};
use crate::room::Room;

/// What a [`Table`] tells its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableEvent {
    /// The rows are wanted in this order: read the first page again.
    Ordered(TableOrder),
    /// A row was clicked, or reached with the keys. Counted from 0 on the page shown.
    Picked(usize),
    /// The tick box of a row was clicked, or the row itself. Only with [`Table::ticked`] and
    /// [`Table::set_picks`].
    Ticked(usize),
    /// The tick box over the rows was clicked.
    AllTicked,
    /// Nothing is marked anymore: the marked row was clicked again, or Esc was pressed.
    Unmarked,
    /// The keys went past the last row (`true`) or the first one (`false`) of the page.
    PastEnd(bool),
}

/// Draws the cells of one row, one for each column. It is asked only for rows on screen.
pub type DrawCells = Rc<dyn Fn(usize, &mut Window, &mut App) -> Vec<AnyElement>>;

/// How the tick box of a row stands. It is asked only for rows on screen.
pub type RowTick = Rc<dyn Fn(usize, &App) -> Tick>;

/// Whether the keys may mark a row. It is asked only for the row they come to.
pub type KeysReach = Rc<dyn Fn(usize, &App) -> bool>;

/// A table over the rows its owner holds. The owner keeps the rows of one page and draws
/// their cells; the table draws the rest.
pub struct Table {
    columns: Vec<TableColumn>,
    /// The columns that find room, `None` for each that is left out.
    shown: Vec<Option<TableColumn>>,
    room: Room,
    order: Option<TableOrder>,
    cells: DrawCells,
    ticks: Option<RowTick>,
    /// Rows are being picked. The owner draws their tick boxes in the cells.
    picks: Option<RowTick>,
    /// How the tick box over the rows stands.
    all: Tick,
    /// How many rows the page has. Nothing is said about them until they were read.
    rows: Option<usize>,
    marked: Option<usize>,
    /// Which rows the keys may mark, when they can't go to all of them.
    reach: Option<KeysReach>,
    /// The rows can't be marked, and only what stands in them can be clicked.
    still: bool,
    /// What is said when there are no rows.
    empty: SharedString,
    row_height: f32,
    sides: (f32, f32),
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
}

impl Table {
    pub fn new(
        columns: Vec<TableColumn>,
        cells: impl Fn(usize, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            columns,
            shown: Vec::new(),
            room: Room::new(),
            order: None,
            cells: Rc::new(cells),
            ticks: None,
            picks: None,
            all: Tick::Empty,
            rows: None,
            marked: None,
            reach: None,
            still: false,
            empty: "Nothing found.".into(),
            row_height: 33.0,
            sides: (26.0, 26.0),
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// The order the rows come in at first.
    pub fn ordered_by(mut self, key: &'static str, falls: bool) -> Self {
        self.order = Some(TableOrder {
            key: key.into(),
            falls,
        });
        self
    }

    /// How high a row is, when it isn't 33 px, such as 41 with a picture in it.
    pub fn row_height(mut self, height: f32) -> Self {
        self.row_height = height;
        self
    }

    /// The room at the left and at the right, when it isn't 26 px, such as in a dialog.
    pub fn sides(mut self, left: f32, right: f32) -> Self {
        self.sides = (left, right);
        self
    }

    /// Puts a tick box before each row and one over them. A click on a row ticks it instead of
    /// marking it, and the words of a row that is off are quiet.
    pub fn ticked(mut self, tick: impl Fn(usize, &App) -> Tick + 'static) -> Self {
        self.ticks = Some(Rc::new(tick));
        self
    }

    /// Lets rows be picked for a while, or marked again with `None`. A click on a row tells
    /// [`TableEvent::Ticked`], a picked row is filled, and the owner draws the tick boxes.
    pub fn set_picks(&mut self, picks: Option<RowTick>, cx: &mut Context<Self>) {
        self.picks = picks;
        self.marked = None;
        cx.notify();
    }

    /// Keeps the keys from rows for which `reach` says no, such as those where a click opens a
    /// page. They stop before such a row.
    pub fn keys_reach(mut self, reach: impl Fn(usize, &App) -> bool + 'static) -> Self {
        self.reach = Some(Rc::new(reach));
        self
    }

    /// Keeps the rows from being marked, for a list where only a button in each row does
    /// something.
    pub fn still(mut self) -> Self {
        self.still = true;
        self
    }

    /// Says these words when there are no rows, such as when there never were any.
    pub fn say_when_empty(&mut self, words: impl Into<SharedString>) {
        self.empty = words.into();
    }

    /// Says how the tick box over the rows stands.
    pub fn set_all_tick(&mut self, all: Tick, cx: &mut Context<Self>) {
        self.all = all;
        cx.notify();
    }

    /// Shows other columns, such as fewer while a side panel is open.
    pub fn set_columns(&mut self, columns: Vec<TableColumn>, cx: &mut Context<Self>) {
        if self.columns != columns {
            self.columns = columns;
            cx.notify();
        }
    }

    /// How much room the table has from side to side.
    pub fn width(&self, window: &Window) -> f32 {
        self.room.width(window)
    }

    /// Puts the rows in another order without telling the owner, such as for another tab.
    pub fn set_order(&mut self, order: TableOrder, cx: &mut Context<Self>) {
        self.order = Some(order);
        cx.notify();
    }

    pub fn order(&self) -> Option<&TableOrder> {
        self.order.as_ref()
    }

    /// Takes how many rows the page has, after they were read, and which one is marked.
    /// `from_top` shows the first row, for another page or another search.
    pub fn set_rows(
        &mut self,
        rows: usize,
        marked: Option<usize>,
        from_top: bool,
        cx: &mut Context<Self>,
    ) {
        self.rows = Some(rows);
        self.marked = marked.filter(|at| *at < rows);
        if from_top {
            self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        }
        cx.notify();
    }

    /// Shows no rows and says nothing about it until other rows are read.
    pub fn forget_rows(&mut self, cx: &mut Context<Self>) {
        self.rows = None;
        self.marked = None;
        cx.notify();
    }

    /// Marks a row and brings it into sight, without telling the owner.
    pub fn mark(&mut self, row: Option<usize>, cx: &mut Context<Self>) {
        self.marked = row;
        if let Some(row) = row {
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    pub fn marked(&self) -> Option<usize> {
        self.marked
    }

    fn sort(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(column) = self.columns.iter().find(|column| column.key == key) else {
            return;
        };
        let falls = match &self.order {
            Some(order) if order.key == column.key => !order.falls,
            _ => column.falls_first,
        };
        let order = TableOrder {
            key: column.key.clone(),
            falls,
        };
        self.order = Some(order.clone());
        cx.emit(TableEvent::Ordered(order));
        cx.notify();
    }

    fn pick(&mut self, row: usize, cx: &mut Context<Self>) {
        self.mark(Some(row), cx);
        cx.emit(TableEvent::Picked(row));
    }

    /// Marks the row that the keys come to, unless they can't go there.
    fn step(&mut self, row: usize, cx: &mut Context<Self>) {
        if self.reach.as_ref().is_none_or(|reach| reach(row, cx)) {
            self.pick(row, cx);
        }
    }

    fn unmark(&mut self, cx: &mut Context<Self>) {
        self.mark(None, cx);
        cx.emit(TableEvent::Unmarked);
    }

    fn click(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if self.still {
            return;
        }
        if let Some(tick) = self.ticks.as_ref().or(self.picks.as_ref()) {
            if tick(row, cx) != Tick::Off {
                cx.emit(TableEvent::Ticked(row));
            }
        } else if self.marked == Some(row) {
            self.unmark(cx);
        } else {
            self.pick(row, cx);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.ticks.is_some() || self.picks.is_some() || self.still {
            return;
        }
        let rows = self.rows.unwrap_or(0);
        match (event.keystroke.key.as_str(), self.marked) {
            ("escape", Some(_)) => self.unmark(cx),
            ("down", None) if rows > 0 => self.step(0, cx),
            ("down", Some(at)) if at + 1 < rows => self.step(at + 1, cx),
            ("down", Some(_)) => cx.emit(TableEvent::PastEnd(true)),
            ("up", Some(0)) => cx.emit(TableEvent::PastEnd(false)),
            ("up", Some(at)) => self.step(at - 1, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn head(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let columns = self.shown.iter().enumerate();
        let columns = columns.filter_map(|(at, column)| Some((at, column.as_ref()?)));
        let names = columns.map(|(at, column)| {
            let name = column_name(column, self.order.as_ref(), cx);
            let box_ = cell(column).id(("column", at));
            if !column.sorts {
                return box_.child(name);
            }
            let key = column.key.clone();
            box_.cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.sort(&key, cx)))
                .child(name.hover(move |style| style.text_color(colors.ink)))
        });
        cells_line(self.sides)
            .flex_none()
            .h(px(28.0))
            .border_b_1()
            .border_color(colors.edge)
            .when(self.ticks.is_some(), |this| {
                let all = tick_box(self.all, cx).id("all-rows").cursor_pointer();
                this.child(all.on_click(cx.listener(|_, _, _, cx| cx.emit(TableEvent::AllTicked))))
            })
            .children(names)
    }

    fn row(&self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let picked = self.picks.as_ref().map(|tick| tick(at, cx));
        let marked = self.marked == Some(at) || picked == Some(Tick::Ticked);
        let tick = self.ticks.as_ref().map(|tick| tick(at, cx));
        let off = tick == Some(Tick::Off);
        let cells = (self.cells)(at, window, cx);
        let cells = self.shown.iter().zip(cells);
        let cells =
            cells.filter_map(|(column, content)| Some(cell(column.as_ref()?).child(content)));
        cells_line(self.sides)
            .id(("row", at))
            .h(px(self.row_height))
            .border_b_1()
            .border_color(colors.line)
            .text_body()
            .text_color(if off { colors.soft } else { colors.ink })
            .when(!off && !self.still, |this| this.cursor_pointer())
            .when(marked, |this| this.bg(colors.pick))
            .when(!marked && !self.still, |this| {
                this.hover(move |style| style.bg(colors.hover))
            })
            .on_click(cx.listener(move |this, _, window, cx| this.click(at, window, cx)))
            .children(tick.map(|tick| tick_box(tick, cx)))
            .children(cells)
            .into_any_element()
    }
}

impl EventEmitter<TableEvent> for Table {}

impl Focusable for Table {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Table {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let (left, right) = self.sides;
        let ticks = self.ticks.as_ref().map_or(0.0, |_| TICK + GAP);
        let width = self.room.width(window) - ticks;
        self.shown = columns_in(&self.columns, width, (left, right));
        let rows = self.rows.unwrap_or(0);
        let list = uniform_list(
            "rows",
            rows,
            cx.processor(|this, range: std::ops::Range<usize>, window, cx| {
                range.map(|at| this.row(at, window, cx)).collect()
            }),
        );
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(self.room.probe(cx.weak_entity()))
            .child(self.head(cx))
            .when(self.rows == Some(0), |this| {
                this.child(
                    div()
                        .p(px(26.0))
                        .text_body()
                        .line_height(px(20.0))
                        .text_color(colors.soft)
                        .child(self.empty.clone()),
                )
            })
            .when(rows > 0, |this| {
                this.child(list.track_scroll(&self.scroll).flex_1().min_h_0())
            })
    }
}
