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
        Pages, PagesEvent, Table, TableEvent, TableOrder, amount::count, list_bar, list_count,
    },
};

/// The list with its pages.
pub(super) struct CallList {
    pub(super) frame: Frame,
    pub(super) pages: Entity<Pages>,
    pub(super) table: Entity<Table>,
    /// The calls of the page shown.
    pub(super) rows: Vec<Call>,
    /// How many there are. Missing until the first page was read.
    total: Option<u64>,
    /// The page that is being read is shown from its top.
    pub(super) from_top: bool,
    pub(super) reading: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl CallList {
    pub(super) fn new(frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
            cx.subscribe(&pages, |this, _, _: &PagesEvent, cx| this.read(true, cx)),
            cx.subscribe(&table, |this, _, event, cx| match event {
                TableEvent::Ordered(_) => this.search(cx),
                TableEvent::Picked(row) => this.open_row(*row, cx),
                _ => {}
            }),
        ];
        let mut this = Self {
            frame,
            pages,
            table,
            rows: Vec::new(),
            total: None,
            from_top: false,
            reading: None,
            _heard: heard,
        };
        this.read(true, cx);
        this
    }

    /// Shows the newest calls first again.
    pub(super) fn show_newest(&mut self, cx: &mut Context<Self>) {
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

    /// The line over the list: how many there are.
    fn bar(&self, cx: &Context<Self>) -> Div {
        // The line with the pages says it too.
        let shown = self.pages.read(cx).is_shown();
        let words = self.total.filter(|_| !shown).map(|total| match total {
            1 => "1 call".to_string(),
            total => format!("{} calls", count(total)),
        });
        list_bar().children(words.map(|words| list_count(words, cx)))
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
