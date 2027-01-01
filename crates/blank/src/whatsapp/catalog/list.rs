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
    Frame, Place,
    chats::Files,
    parts::{
        FilterRow, FindEvent, FindField, Pages, PagesEvent, Table, TableEvent, ask, list_asked,
        list_bar, query_asked,
    },
};

/// How wide the search field is, alone and with a side panel beside the list.
const FIND_WIDTH: (f32, f32) = (252.0, 204.0);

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
    /// The code of the product whose panel stands beside the list.
    beside: Option<String>,
    /// The first (`true`) or the last row of the page that is read next is to be opened.
    toward: Option<bool>,
    _heard: Vec<Subscription>,
}

impl ProductList {
    pub(super) fn new(frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| FindField::new("Search products", window, cx).width(FIND_WIDTH.0));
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
            cx.subscribe(&table, |this, _, event, cx| this.table_said(event, cx)),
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
            beside: None,
            toward: None,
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

    fn table_said(&mut self, event: &TableEvent, cx: &mut Context<Self>) {
        match event {
            TableEvent::Ordered(_) => self.search(cx),
            TableEvent::Picked(at) => self.open_row(*at, cx),
            TableEvent::Unmarked => self.frame.close_side(cx),
            TableEvent::PastEnd(forward) => {
                // The pages tell when they turn, and the page is read then.
                self.toward = Some(*forward);
                let before = self.pages.read(cx).offset();
                let pages = &self.pages;
                pages.update(cx, |pages, cx| pages.turn(*forward, cx));
                if self.pages.read(cx).offset() == before {
                    self.toward = None;
                }
            }
            TableEvent::Ticked(_) | TableEvent::AllTicked => {}
        }
    }

    fn open_row(&self, at: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.read.as_ref().and_then(|read| read.rows.get(at)) {
            let code = row.code.clone();
            self.frame.open(Place::Product { code }, cx);
        }
    }

    /// Reads the first page for other words, filters or another order.
    fn search(&mut self, cx: &mut Context<Self>) {
        self.toward = None;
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
        let marked = self.marked();
        self.table.update(cx, |table, cx| {
            table.set_rows(rows, marked, from_top, cx);
        });
        if let Some(forward) = self.toward.take() {
            let row = if forward { 0 } else { rows.saturating_sub(1) };
            self.open_row(row, cx);
        }
        cx.notify();
    }

    /// The row whose panel stands beside the list.
    fn marked(&self) -> Option<usize> {
        let (code, read) = (self.beside.as_ref()?, self.read.as_ref()?);
        read.rows.iter().position(|row| row.code == *code)
    }

    /// Takes which product stands beside the list now: marks its row and makes room.
    pub(super) fn set_beside(&mut self, code: Option<String>, cx: &mut Context<Self>) {
        let narrow = code.is_some();
        self.beside = code;
        let width = if narrow { FIND_WIDTH.1 } else { FIND_WIDTH.0 };
        self.find.update(cx, |find, cx| find.set_width(width, cx));
        let marked = self.marked();
        self.table.update(cx, |table, cx| {
            table.set_columns(columns(narrow), cx);
            table.mark(marked, cx);
        });
        cx.notify();
    }

    fn cells(&self, at: usize, cx: &App) -> Vec<AnyElement> {
        let Some(row) = self.read.as_ref().and_then(|read| read.rows.get(at)) else {
            return Vec::new();
        };
        let searched = self.find.read(cx).words(cx);
        cells(row, self.beside.is_some(), searched, &self.files, cx)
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
