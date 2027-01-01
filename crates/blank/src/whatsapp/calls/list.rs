//! The list of calls: what it holds, and what a click does in it.

use blank_protocol::whatsapp::{Call, Listed};
use gpui::{
    App, Context, Div, Entity, FocusHandle, Focusable, IntoElement, Render, Subscription, Task,
    Window, div, prelude::*, px,
};

use super::rows::{TIME, columns};
use crate::whatsapp::{
    Frame, Place,
    parts::{
        Filter, FilterEvent, FilterRow, FindEvent, FindField, Pages, PagesEvent, Table, TableEvent,
        TableOrder, amount::count, list_bar, list_count,
    },
};

/// How wide the search field is.
const FIND_WIDTH: f32 = 252.0;

/// The list with its search field, filters and pages.
pub(super) struct CallList {
    pub(super) frame: Frame,
    pub(super) find: Entity<FindField>,
    pub(super) filters: Entity<FilterRow>,
    pub(super) pages: Entity<Pages>,
    pub(super) table: Entity<Table>,
    /// The calls of the page shown.
    pub(super) rows: Vec<Call>,
    /// How many the search and the filters leave. Missing until the first page was read.
    total: Option<u64>,
    /// The page that is being read is shown from its top.
    pub(super) from_top: bool,
    pub(super) reading: Option<Task<()>>,
    pub(super) values_read: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

/// The filters over the list.
fn filters_offered() -> Vec<Filter> {
    vec![
        Filter::values("kind", "Call"),
        Filter::values("number", "Number"),
        Filter::values("taken_by", "Taken by"),
        Filter::days(TIME, "Date"),
    ]
}

impl CallList {
    pub(super) fn new(frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| {
            let find = FindField::new("Search name or number", window, cx);
            find.width(FIND_WIDTH)
        });
        let filters = cx.new(|cx| FilterRow::new(filters_offered(), cx).wraps());
        let pages = cx.new(|cx| Pages::new(window, cx));
        let list = cx.weak_entity();
        let table = cx.new(|cx| {
            let cells = move |row: usize, _: &mut Window, cx: &mut App| {
                let shown = list.upgrade();
                shown
                    .map(|shown| shown.read(cx).cells(row, cx))
                    .unwrap_or_default()
            };
            // A click on a row opens its chat, so the keys don't go through the rows.
            Table::new(columns(), cells, cx)
                .ordered_by(TIME, true)
                .keys_reach(|_, _| false)
        });
        let heard = vec![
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
            cx.subscribe(&table, |this, _, event, cx| match event {
                TableEvent::Ordered(_) => this.search(cx),
                TableEvent::Picked(row) => this.open_row(*row, cx),
                _ => {}
            }),
        ];
        let mut this = Self {
            frame,
            find,
            filters,
            pages,
            table,
            rows: Vec::new(),
            total: None,
            from_top: false,
            reading: None,
            values_read: None,
            _heard: heard,
        };
        this.read(true, cx);
        this
    }

    /// Shows every call, with nothing searched or filtered.
    pub(super) fn show_all(&mut self, cx: &mut Context<Self>) {
        self.find.update(cx, |find, cx| find.set_words("", cx));
        self.filters.update(cx, |filters, cx| {
            // Nothing stays picked for a filter that was gone.
            filters.set_filters(Vec::new(), cx);
            filters.set_filters(filters_offered(), cx);
        });
        let newest = TableOrder {
            key: TIME.into(),
            falls: true,
        };
        self.table
            .update(cx, |table, cx| table.set_order(newest, cx));
        self.search(cx);
    }

    /// Opens the chat that a call belongs to.
    fn open_row(&mut self, row: usize, cx: &mut Context<Self>) {
        // Nothing stays marked for when somebody comes back.
        self.table.update(cx, |table, cx| table.mark(None, cx));
        if let Some(call) = self.rows.get(row) {
            let chat = Some(call.chat.clone());
            self.frame.open(Place::Chats { chat }, cx);
        }
    }

    /// Takes the page that was read.
    pub(super) fn came(&mut self, page: Listed<Call>, cx: &mut Context<Self>) {
        let pages = &self.pages;
        if pages.update(cx, |pages, cx| pages.set_total(page.total, cx)) {
            return self.read(true, cx);
        }
        self.rows = page.rows;
        self.total = Some(page.total);
        let (rows, from_top) = (self.rows.len(), std::mem::take(&mut self.from_top));
        self.table
            .update(cx, |table, cx| table.set_rows(rows, None, from_top, cx));
        cx.notify();
    }

    /// The line over the list: the search field, the filters and how many there are.
    fn bar(&self, cx: &Context<Self>) -> Div {
        // The line with the pages says it too.
        let shown = self.pages.read(cx).is_shown();
        let words = self.total.filter(|_| !shown).map(|total| match total {
            1 => "1 call".to_string(),
            total => format!("{} calls", count(total)),
        });
        list_bar()
            .child(self.find.clone())
            .child(self.filters.clone())
            .children(words.map(|words| list_count(words, cx)))
    }
}

impl Focusable for CallList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

impl Render for CallList {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h(px(0.0))
            .child(self.bar(cx))
            .child(self.table.clone())
            .child(self.pages.clone())
    }
}
