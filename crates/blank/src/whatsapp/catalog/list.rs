//! The list of products: the search and the filters over it, its pages, and the product whose
//! panel stands beside it.

use blank_protocol::{
    call,
    whatsapp::{Listed, Part, ProductLine, WhatsAppNews},
};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Subscription,
    Task, Window, div, prelude::*,
};

use super::{
    picture::{SMALL, product_files},
    rows::{cells, columns},
};
use crate::whatsapp::{
    Frame,
    chats::Files,
    parts::{
        FilterRow, FindEvent, FindField, Pages, PagesEvent, Table, TableEvent, ask, list_asked,
        list_bar, query_asked,
    },
};

/// How wide the search field is.
const FIND_WIDTH: f32 = 252.0;

/// The products with their search field, filters and pages.
pub(super) struct ProductList {
    frame: Frame,
    find: Entity<FindField>,
    filters: Entity<FilterRow>,
    pages: Entity<Pages>,
    table: Entity<Table>,
    files: Entity<Files>,
    /// The page shown. Missing until it was read.
    read: Option<Listed<ProductLine>>,
    reading: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl ProductList {
    pub(super) fn new(frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| FindField::new("Search products", window, cx).width(FIND_WIDTH));
        let filters = cx.new(|cx| FilterRow::new(Vec::new(), cx).wraps());
        let pages = cx.new(|cx| Pages::new(window, cx));
        let files = product_files(&frame, SMALL, SMALL, cx);
        let this = cx.weak_entity();
        let table = cx.new(|cx| {
            let cells = move |at, _: &mut Window, cx: &mut App| {
                let cells = this.read_with(cx, |this, cx| this.cells(at, cx));
                cells.unwrap_or_default()
            };
            let table = Table::new(columns(false), cells, cx).row_height(41.0);
            table.ordered_by("name", false)
        });
        let heard = vec![
            cx.subscribe(&find, |this, _, event, cx| {
                if *event == FindEvent::Changed {
                    this.search(cx);
                }
            }),
            cx.subscribe(&pages, |this, _, _: &PagesEvent, cx| {
                this.read_page(true, cx);
            }),
            cx.subscribe(&table, |this, _, event, cx| {
                if matches!(event, TableEvent::Ordered(_)) {
                    this.search(cx);
                }
            }),
            cx.observe(&files, |this, _, cx| {
                this.table.update(cx, |_, cx| cx.notify())
            }),
        ];
        let mut this = Self {
            frame,
            find,
            filters,
            pages,
            table,
            files,
            read: None,
            reading: None,
            _heard: heard,
        };
        this.read_page(true, cx);
        this
    }

    /// Something in WhatsApp changed: reads the page again when it is about the catalog.
    pub(super) fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Catalog) {
            self.read_page(false, cx);
        }
    }

    /// Reads the first page for other words, filters or another order.
    fn search(&mut self, cx: &mut Context<Self>) {
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read_page(true, cx);
        cx.notify();
    }

    /// Reads the page shown. `from_top` shows its first row.
    fn read_page(&mut self, from_top: bool, cx: &mut Context<Self>) {
        let query = query_asked(&self.find, &self.filters, None, cx);
        let order = self.table.read(cx).order().cloned();
        let asked = list_asked(query, order.as_ref(), &self.pages, cx);
        let came = move |this: &mut Self, read, cx: &mut Context<Self>| {
            this.came(read, from_top, cx);
        };
        self.reading = ask::<call::WhatsAppCatalog, _>(&self.frame, asked, cx, came);
    }

    fn came(&mut self, read: Listed<ProductLine>, from_top: bool, cx: &mut Context<Self>) {
        let (rows, total) = (read.rows.len(), read.total);
        let pages = &self.pages;
        if pages.update(cx, |pages, cx| pages.set_total(total, cx)) {
            return self.read_page(true, cx);
        }
        self.read = Some(read);
        self.table.update(cx, |table, cx| {
            table.set_rows(rows, None, from_top, cx);
        });
        cx.notify();
    }

    fn cells(&self, at: usize, cx: &App) -> Vec<AnyElement> {
        let Some(row) = self.read.as_ref().and_then(|read| read.rows.get(at)) else {
            return Vec::new();
        };
        let searched = self.find.read(cx).words(cx);
        cells(row, false, searched, &self.files, cx)
    }
}

impl Focusable for ProductList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

impl Render for ProductList {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(list_bar().child(self.find.clone()))
            .child(self.table.clone())
            .child(self.pages.clone())
    }
}
