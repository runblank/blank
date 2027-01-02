//! The list of products: the search and the filters over it, its pages, and the product whose
//! panel stands beside it.

use blank_core::ListQuery;
use blank_protocol::{
    Nothing, call,
    whatsapp::{CatalogSetup, ListName, ListOf, Listed, Part, ProductLine, WhatsAppNews},
};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, SharedString,
    Subscription, Task, Window, div, prelude::*,
};

use super::{
    picture::{SMALL, product_files},
    rows::{NONE_LEFT, NOT_SENT, SOME_LEFT, cells, columns, filter_words},
};
use crate::whatsapp::{
    Frame, Place,
    chats::Files,
    parts::{
        Filter, FilterEvent, FilterRow, FilterValue, FindEvent, FindField, Pages, PagesEvent,
        Picked, Table, TableEvent, ask, list_asked, query_asked, values_asked, values_offered,
    },
};

/// How wide the search field is, alone and with a side panel beside the list.
const FIND_WIDTH: (f32, f32) = (252.0, 204.0);

/// The column of the filter over what Meta says.
pub(super) const STATE: &str = "state";

/// The column of the filter over whether any are left.
const IN_STOCK: &str = "in_stock";

/// The products with their search field, filters and pages.
pub(super) struct ProductList {
    pub(super) frame: Frame,
    find: Entity<FindField>,
    pub(super) filters: Entity<FilterRow>,
    pub(super) pages: Entity<Pages>,
    pub(super) table: Entity<Table>,
    files: Entity<Files>,
    /// Where the products come from.
    pub(super) setup: Option<CatalogSetup>,
    /// The page shown. Missing until it was read.
    pub(super) read: Option<Listed<ProductLine>>,
    reading: Option<Task<()>>,
    reading_setup: Option<Task<()>>,
    reading_values: Option<Task<()>>,
    /// The code of the product whose panel stands beside the list.
    beside: Option<String>,
    /// The first (`true`) or the last row of the page that is read next is to be opened.
    toward: Option<bool>,
    _heard: Vec<Subscription>,
}

impl ProductList {
    pub(super) fn new(frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| {
            FindField::new("Search products", window, cx)
                .width(FIND_WIDTH.0)
                .gives_way()
        });
        let filters = vec![
            Filter::values(STATE, "Status"),
            Filter::values(IN_STOCK, "In stock"),
        ];
        let filters = cx.new(|cx| FilterRow::new(filters, cx).wraps());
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
            cx.subscribe(&filters, |this, _, event, cx| match event {
                FilterEvent::Opened(key) => this.read_values(key.clone(), cx),
                FilterEvent::Changed => this.search(cx),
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
            setup: None,
            read: None,
            reading: None,
            reading_setup: None,
            reading_values: None,
            beside: None,
            toward: None,
            _heard: heard,
        };
        this.read_setup(cx);
        this.read_page(true, cx);
        this
    }

    /// Something in WhatsApp changed: reads the page again when it is about the catalog.
    pub(super) fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Catalog) {
            self.read_setup(cx);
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

    /// Leaves only the products that Meta doesn't have.
    pub(super) fn show_not_sent(&mut self, cx: &mut Context<Self>) {
        let not_sent = FilterValue {
            key: NOT_SENT.into(),
            words: filter_words(NOT_SENT),
            count: self.setup.as_ref().map_or(0, |setup| setup.not_sent),
        };
        let picked = Some(Picked::Values(vec![not_sent]));
        let filters = &self.filters;
        filters.update(cx, |filters, cx| filters.pick(STATE, picked, cx));
    }

    fn read_setup(&mut self, cx: &mut Context<Self>) {
        let came = |this: &mut Self, setup, cx: &mut Context<Self>| {
            this.setup = setup;
            cx.notify();
        };
        self.reading_setup =
            ask::<call::WhatsAppCatalogSetup, _>(&self.frame, Nothing {}, cx, came);
    }

    /// What is searched and filtered, without the filter over the column `beside`.
    fn query(&self, beside: Option<&str>, cx: &App) -> ListQuery {
        let mut query = query_asked(&self.find, &self.filters, beside, cx);
        // The column holds how many there are, and the filter is set to words.
        for filter in &mut query.filters {
            if filter.column == IN_STOCK {
                let (left, none) =
                    (filter.keep.iter()).partition::<Vec<_>, _>(|it| *it != NONE_LEFT);
                let both = !left.is_empty() && !none.is_empty();
                *filter = in_stock((!both).then_some(none.is_empty()));
            }
        }
        query
    }

    /// Counts for the filter how many products are in stock, and how many are sold out.
    fn count_stock(&mut self, cx: &mut Context<Self>) {
        let query = self.query(Some(IN_STOCK), cx);
        let counted = move |left| {
            let mut find = query.clone();
            find.filters.push(in_stock(Some(left)));
            ListOf {
                find,
                from: 0,
                count: 0,
            }
        };
        let left = counted(true);
        let came = move |this: &mut Self, left: Listed<_>, cx: &mut Context<Self>| {
            let came = move |this: &mut Self, none: Listed<_>, cx: &mut Context<Self>| {
                let counts = [(SOME_LEFT, left.total), (NONE_LEFT, none.total)];
                let values = counts.into_iter().filter(|(_, count)| *count > 0);
                let values = values.map(|(key, count)| FilterValue {
                    key: key.into(),
                    words: filter_words(key),
                    count,
                });
                let (values, filters) = (values.collect(), &this.filters);
                filters.update(cx, |filters, cx| filters.set_values(IN_STOCK, values, cx));
            };
            let (frame, none) = (this.frame.clone(), counted(false));
            this.reading_values = ask::<call::WhatsAppCatalog, _>(&frame, none, cx, came);
        };
        self.reading_values = ask::<call::WhatsAppCatalog, _>(&self.frame, left, cx, came);
    }

    /// Reads the values the filter `key` offers.
    fn read_values(&mut self, key: SharedString, cx: &mut Context<Self>) {
        if key == IN_STOCK {
            return self.count_stock(cx);
        }
        let query = self.query(Some(&key), cx);
        let asked = values_asked(ListName::Products, &key, query);
        let came = move |this: &mut Self, values, cx: &mut Context<Self>| {
            let values = values_offered(values, filter_words);
            let filters = &this.filters;
            filters.update(cx, |filters, cx| filters.set_values(&key, values, cx));
        };
        self.reading_values = ask::<call::WhatsAppValues, _>(&self.frame, asked, cx, came);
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
        let query = self.query(None, cx);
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

    pub(super) fn find(&self) -> &Entity<FindField> {
        &self.find
    }
}

/// Leaves the products of which some are left, or none, or with nothing said all of them.
fn in_stock(left: Option<bool>) -> blank_core::Filter {
    blank_core::Filter {
        column: IN_STOCK.to_string(),
        keep: Vec::new(),
        from: (left == Some(true)).then(|| "1".to_string()),
        to: (left == Some(false)).then(|| "0".to_string()),
    }
}

impl Focusable for ProductList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

impl Render for ProductList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .children(self.notice(cx))
            .child(self.bar(window, cx))
            .child(self.table.clone())
            .child(self.pages.clone())
    }
}
