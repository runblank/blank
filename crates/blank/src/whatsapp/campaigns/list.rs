//! The list of campaigns: what it holds, and what a click or a key does in it.

use blank_protocol::whatsapp::{CampaignLine, Listed};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Subscription, Task, Window,
    div, prelude::*, px,
};

use super::{bar::filters_offered, rows::columns};
use crate::whatsapp::{
    Frame,
    parts::{FilterEvent, FilterRow, FindEvent, FindField, Pages, PagesEvent, Table, TableEvent},
};

/// How many campaigns the search and the filters leave, and how many there are.
#[derive(Clone, Copy)]
pub(super) struct Known {
    pub total: u64,
    pub all: u64,
}

/// The list with its search field, filters and pages.
pub(super) struct CampaignList {
    pub(super) frame: Frame,
    pub(super) find: Entity<FindField>,
    pub(super) filters: Entity<FilterRow>,
    pub(super) pages: Entity<Pages>,
    pub(super) table: Entity<Table>,
    /// The campaigns of the page shown.
    pub(super) rows: Vec<CampaignLine>,
    /// Missing until the first page was read.
    pub(super) known: Option<Known>,
    /// The page that is being read is shown from its top.
    pub(super) from_top: bool,
    pub(super) reading: Option<Task<()>>,
    /// Something changed while the page was being read, so it has to be read again.
    pub(super) stale: bool,
    pub(super) values_read: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl CampaignList {
    pub(super) fn new(frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| FindField::new("Search campaigns", window, cx));
        let filters = cx.new(|cx| FilterRow::new(filters_offered(), cx).wraps());
        let pages = cx.new(|cx| Pages::new(window, cx));
        let list = cx.weak_entity();
        let table = cx.new(|cx| {
            let cells = move |row: usize, _: &mut Window, cx: &mut App| {
                let list = list.upgrade();
                list.map(|list| list.read(cx).cells(row, cx))
                    .unwrap_or_default()
            };
            Table::new(columns(), cells, cx).ordered_by("goes_out_at", true)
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
            cx.subscribe(&table, |this, _, event, cx| this.asked(event, cx)),
        ];
        let mut this = Self {
            frame,
            find,
            filters,
            pages,
            table,
            rows: Vec::new(),
            known: None,
            from_top: false,
            reading: None,
            stale: false,
            values_read: None,
            _heard: heard,
        };
        this.read(true, cx);
        this
    }

    /// What the table asks for.
    fn asked(&mut self, event: &TableEvent, cx: &mut Context<Self>) {
        if matches!(event, TableEvent::Ordered(_)) {
            self.search(cx);
        }
    }

    /// Takes the page that was read.
    pub(super) fn came(&mut self, page: Listed<CampaignLine>, cx: &mut Context<Self>) {
        let Listed {
            rows, total, all, ..
        } = page;
        let pages = &self.pages;
        if pages.update(cx, |pages, cx| pages.set_total(total, cx)) {
            return self.read(true, cx);
        }
        self.rows = rows;
        self.known = Some(Known { total, all });
        let (rows, from_top) = (self.rows.len(), std::mem::take(&mut self.from_top));
        self.table.update(cx, |table, cx| {
            table.set_rows(rows, None, from_top, cx);
        });
        cx.notify();
    }
}

impl Focusable for CampaignList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

impl Render for CampaignList {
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
