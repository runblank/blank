//! The list of flows: what it holds, and what a click or a key does in it.

use blank_protocol::whatsapp::{FlowLine, Listed};
use gpui::{
    App, Context, Div, Entity, FocusHandle, Focusable, Render, Subscription, Task, Window, div,
    prelude::*, px,
};

use super::{find_place::EDITED, rows::columns};
use crate::whatsapp::{
    Frame, Place,
    parts::{
        Filter, FilterEvent, FilterRow, FindEvent, FindField, Pages, PagesEvent, Table, TableEvent,
        amount::count, filter_bar, list_count,
    },
};

/// How wide the search field is, alone and with a side panel beside the list.
const FIND_WIDTH: (f32, f32) = (252.0, 204.0);

/// The room the line over the list needs without how many there are.
const LINE: f32 = 575.0;

/// The list with its search field, filters and pages.
pub(super) struct FlowList {
    pub(super) frame: Frame,
    pub(super) find: Entity<FindField>,
    pub(super) filters: Entity<FilterRow>,
    pub(super) pages: Entity<Pages>,
    pub(super) table: Entity<Table>,
    /// The flows of the page shown.
    pub(super) rows: Vec<FlowLine>,
    /// How many the search and the filters leave. Missing until the first page was read.
    total: Option<u64>,
    /// The flow whose panel stands beside the list.
    pub(super) beside: Option<String>,
    /// The next page was reached with the keys: whether its first row is marked, or its last.
    pub(super) toward: Option<bool>,
    /// The page that is being read is shown from its top.
    pub(super) from_top: bool,
    pub(super) reading: Option<Task<()>>,
    pub(super) values_read: Option<Task<()>>,
    _heard: [Subscription; 4],
}

fn filters_offered() -> Vec<Filter> {
    vec![
        Filter::values("state", "Status"),
        Filter::values("answers_go_to", "Answers saved in"),
        Filter::days(EDITED, "Last edited"),
    ]
}

impl FlowList {
    pub(super) fn new(
        frame: Frame,
        beside: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let find = cx.new(|cx| FindField::new("Search flows", window, cx).gives_way());
        let filters = cx.new(|cx| FilterRow::new(filters_offered(), cx).wraps());
        let pages = cx.new(|cx| Pages::new(window, cx));
        let list = cx.weak_entity();
        let table = cx.new(|cx| {
            let cells = move |row: usize, _: &mut Window, cx: &mut App| {
                let list = list.upgrade();
                list.map(|list| list.read(cx).cells(row, cx))
                    .unwrap_or_default()
            };
            Table::new(columns(false), cells, cx).ordered_by(EDITED, true)
        });
        let heard = [
            cx.subscribe(&find, |this, _, event, cx| {
                if *event == FindEvent::Changed {
                    this.search(cx);
                }
            }),
            cx.subscribe(&filters, |this, _, event, cx| match event {
                FilterEvent::Opened(key) => this.read_values(key, cx),
                FilterEvent::Changed => this.search(cx),
            }),
            cx.subscribe(&pages, |this, _, _: &PagesEvent, cx| this.read(true, cx)),
            cx.subscribe(&table, |this, _, event, cx| this.asked(event, cx)),
        ];
        let mut this = Self {
            frame,
            find,
            filters,
            pages,
            table,
            rows: Vec::new(),
            total: None,
            beside: None,
            toward: None,
            from_top: false,
            reading: None,
            values_read: None,
            _heard: heard,
        };
        this.stand_beside(beside, cx);
        if this.reading.is_none() {
            this.read(true, cx);
        }
        this
    }

    /// What the table asks for.
    fn asked(&mut self, event: &TableEvent, cx: &mut Context<Self>) {
        match event {
            TableEvent::Ordered(_) => self.search(cx),
            TableEvent::Picked(row) => self.open_row(*row, cx),
            TableEvent::Unmarked => self.frame.close_side(cx),
            TableEvent::PastEnd(down) => {
                let before = self.pages.read(cx).offset();
                let down = *down;
                self.pages.update(cx, |pages, cx| pages.turn(down, cx));
                if self.pages.read(cx).offset() != before {
                    self.toward = Some(down);
                }
            }
            TableEvent::Ticked(_) | TableEvent::AllTicked => {}
        }
    }

    /// Opens the panel of a row.
    fn open_row(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(line) = self.rows.get(row) {
            let flow = line.name.clone();
            self.frame.open(Place::Flow { flow }, cx);
        }
    }

    /// Takes which flow stands beside the list now: marks its row and makes room.
    pub(super) fn stand_beside(&mut self, beside: Option<String>, cx: &mut Context<Self>) {
        let open = beside.is_some();
        self.beside = beside;
        let width = if open { FIND_WIDTH.1 } else { FIND_WIDTH.0 };
        self.find.update(cx, |find, cx| find.set_width(width, cx));
        let marked = self.marked();
        self.table.update(cx, |table, cx| {
            table.set_columns(columns(open), cx);
            table.mark(marked, cx);
        });
        if open && marked.is_none() {
            self.find_place(cx);
        }
        cx.notify();
    }

    /// The row of the flow whose panel stands beside the list.
    pub(super) fn marked(&self) -> Option<usize> {
        let beside = self.beside.as_ref()?;
        self.rows.iter().position(|line| line.name == *beside)
    }

    /// Takes the page that was read.
    pub(super) fn came(&mut self, page: Listed<FlowLine>, cx: &mut Context<Self>) {
        let Listed {
            rows, total, all, ..
        } = page;
        let pages = &self.pages;
        if pages.update(cx, |pages, cx| pages.set_total(total, cx)) {
            return self.read(true, cx);
        }
        self.rows = rows;
        self.total = Some(total);
        let marked = self.marked();
        let (rows, from_top) = (self.rows.len(), std::mem::take(&mut self.from_top));
        let empty = match all {
            0 => "No flows yet.",
            _ => "Nothing found.",
        };
        self.table.update(cx, |table, cx| {
            table.say_when_empty(empty);
            table.set_rows(rows, marked, from_top, cx);
        });
        if let Some(down) = self.toward.take()
            && let Some(last) = rows.checked_sub(1)
        {
            let row = if down { 0 } else { last };
            self.table.update(cx, |table, cx| table.mark(Some(row), cx));
            self.open_row(row, cx);
        }
        cx.notify();
    }

    /// The line over the list: the search field, the filters and how many there are.
    fn bar(&self, window: &Window, cx: &Context<Self>) -> Div {
        // The line with the pages says it too.
        let shown = self.pages.read(cx).is_shown();
        let words = self.total.filter(|_| !shown).map(|total| match total {
            1 => "1 flow".to_string(),
            total => format!("{} flows", count(total)),
        });
        let find = vec![self.find.clone().into_any_element()];
        let words = words.map(|words| list_count(words, cx));
        let room = self.table.read(cx).width(window);
        filter_bar(find, &self.filters, words, room, LINE)
    }
}

impl Focusable for FlowList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

impl Render for FlowList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h(px(0.0))
            .child(self.bar(window, cx))
            .child(self.table.clone())
            .child(self.pages.clone())
    }
}
