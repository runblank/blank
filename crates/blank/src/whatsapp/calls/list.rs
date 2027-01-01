//! The list of calls: what it holds, and what a click does in it.

use blank_protocol::whatsapp::{Call, Listed};
use gpui::{
    App, Context, Entity, IntoElement, Render, Subscription, Task, Window, div, prelude::*, px,
};

use super::rows::{TIME, columns};
use crate::whatsapp::{
    Frame,
    parts::{Pages, PagesEvent, Table, TableEvent},
};

/// The list with its pages.
pub(super) struct CallList {
    pub(super) frame: Frame,
    pub(super) pages: Entity<Pages>,
    pub(super) table: Entity<Table>,
    /// The calls of the page shown.
    pub(super) rows: Vec<Call>,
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
            cx.subscribe(&table, |this, _, event, cx| {
                if let TableEvent::Ordered(_) = event {
                    this.search(cx);
                }
            }),
        ];
        let mut this = Self {
            frame,
            pages,
            table,
            rows: Vec::new(),
            from_top: false,
            reading: None,
            _heard: heard,
        };
        this.read(true, cx);
        this
    }

    /// Takes the page that was read.
    pub(super) fn came(&mut self, page: Listed<Call>, cx: &mut Context<Self>) {
        let pages = &self.pages;
        if pages.update(cx, |pages, cx| pages.set_total(page.total, cx)) {
            return self.read(true, cx);
        }
        self.rows = page.rows;
        let (rows, from_top) = (self.rows.len(), std::mem::take(&mut self.from_top));
        self.table
            .update(cx, |table, cx| table.set_rows(rows, None, from_top, cx));
        cx.notify();
    }
}

impl Render for CallList {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h(px(0.0))
            .child(self.table.clone())
            .child(self.pages.clone())
    }
}
