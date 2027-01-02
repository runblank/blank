//! One of the lists of the Links tab: its rows by name, the search over it, and the row whose
//! panel stands beside it.

use blank_core::ListQuery;
use blank_protocol::whatsapp::{Listed, Part, WhatsAppNews};
use blank_ui::Segmented;
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, IntoElement, Render,
    Subscription, Task, Window, div, prelude::*,
};

use super::{
    finder::{Finder, FindingChanged},
    rows::Kept,
};
use crate::whatsapp::{
    Frame,
    parts::{
        Pages, PagesEvent, Table, TableEvent, ask, bar_choices, filter_bar, list_asked, list_bar,
        list_count,
    },
};

/// The room the line over a list needs without how many there are.
const LINE: f32 = 725.0;

/// One list of the Links tab.
pub struct KeptList<K: Kept> {
    frame: Frame,
    /// The choice between the lists of the tab, which stands over each of them.
    switch: Entity<Segmented>,
    finder: Option<Entity<Finder>>,
    table: Entity<Table>,
    pages: Entity<Pages>,
    read: Option<Listed<K::Row>>,
    reading: Option<Task<()>>,
    /// The name of the row whose side panel is open.
    beside: Option<String>,
    /// The first (`true`) or the last row of the page that is read next is to be opened.
    toward: Option<bool>,
    _heard: Vec<Subscription>,
}

impl<K: Kept> KeptList<K> {
    pub fn new(
        frame: Frame,
        switch: Entity<Segmented>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let this = cx.weak_entity();
        let table = cx.new(|cx| {
            let cells = move |at, _: &mut Window, cx: &mut App| {
                let cells = this.read_with(cx, |this, cx| this.cells(at, cx));
                cells.unwrap_or_default()
            };
            let mut table = Table::new(K::columns(false), cells, cx);
            table.say_when_empty(K::EMPTY);
            match K::order() {
                Some((key, falls)) => table.ordered_by(key, falls),
                None => table,
            }
        });
        let pages = cx.new(|cx| Pages::new(window, cx));
        let mut heard = vec![
            cx.subscribe(&table, |this, _, event, cx| this.table_said(event, cx)),
            cx.subscribe(&pages, |this, _, _: &PagesEvent, cx| {
                this.read_page(true, cx)
            }),
        ];
        let finder = K::finding().map(|what| {
            let frame = frame.clone();
            let finder = cx.new(|cx| Finder::new(what, frame, window, cx));
            let changed = |this: &mut Self, _, _: &FindingChanged, cx: &mut Context<Self>| {
                this.search(cx);
            };
            heard.push(cx.subscribe(&finder, changed));
            finder
        });
        let mut this = Self {
            frame,
            switch,
            finder,
            table,
            pages,
            read: None,
            reading: None,
            beside: None,
            toward: None,
            _heard: heard,
        };
        this.read_page(true, cx);
        this
    }

    /// Something in WhatsApp changed: reads the page again when it is about links.
    pub fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Links) {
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
            self.frame.open(K::panel(K::name(row).to_string()), cx);
        }
    }

    /// Reads the first page for other words, filters or another order.
    fn search(&mut self, cx: &mut Context<Self>) {
        self.toward = None;
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read_page(true, cx);
    }

    /// Reads the page shown. `from_top` shows its first row.
    fn read_page(&mut self, from_top: bool, cx: &mut Context<Self>) {
        let finder = self.finder.as_ref();
        let query = finder.map_or_else(ListQuery::default, |finder| finder.read(cx).query(cx));
        let order = self.table.read(cx).order().cloned();
        let asked = list_asked(query, order.as_ref(), &self.pages, cx);
        let came = move |this: &mut Self, read, cx: &mut Context<Self>| {
            this.came(read, from_top, cx);
        };
        self.reading = ask::<K::Call, _>(&self.frame, asked, cx, came);
    }

    fn came(&mut self, read: Listed<K::Row>, from_top: bool, cx: &mut Context<Self>) {
        let (rows, total) = (read.rows.len(), read.total);
        let pages = &self.pages;
        if pages.update(cx, |pages, cx| pages.set_total(total, cx)) {
            return self.read_page(true, cx);
        }
        self.read = Some(read);
        let marked = self.row_beside();
        self.table.update(cx, |table, cx| {
            table.set_rows(rows, marked, from_top, cx);
        });
        if let Some(forward) = self.toward.take() {
            let row = if forward { 0 } else { rows.saturating_sub(1) };
            self.open_row(row, cx);
        }
        cx.notify();
    }

    /// The row whose side panel is open.
    fn row_beside(&self) -> Option<usize> {
        let (name, read) = (self.beside.as_ref()?, self.read.as_ref()?);
        read.rows.iter().position(|row| K::name(row) == name)
    }

    /// The side panel of `name` stands beside the list now, or none. What was just saved is
    /// shown also when it isn't on the page or the search leaves it out: that is cleared then.
    pub fn set_beside(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        self.beside = name;
        let narrow = self.beside.is_some();
        let marked = self.row_beside();
        self.table.update(cx, |table, cx| {
            table.set_columns(K::columns(narrow), cx);
            table.mark(marked, cx);
        });
        let missing = narrow && marked.is_none() && self.read.is_some();
        if let Some(finder) = &self.finder {
            finder.update(cx, |finder, cx| {
                finder.fit(narrow, cx);
                if missing {
                    finder.clear(cx);
                }
            });
        }
        if missing {
            self.search(cx);
        }
        cx.notify();
    }

    fn cells(&self, at: usize, cx: &App) -> Vec<AnyElement> {
        let Some(row) = self.read.as_ref().and_then(|read| read.rows.get(at)) else {
            return Vec::new();
        };
        let finder = self.finder.as_ref();
        let searched = finder.map_or("", |finder| finder.read(cx).words(cx));
        K::cells(row, self.beside.is_some(), searched, cx)
    }

    /// How many rows there are. The line with the pages says it too, and a side panel leaves no
    /// room for it.
    fn count(&self, cx: &App) -> Option<Div> {
        let (finder, read) = (self.finder.as_ref()?, self.read.as_ref()?);
        let words = finder.read(cx).count(read.total, read.all);
        let hidden = self.pages.read(cx).is_shown() || self.beside.is_some();
        (!hidden).then(|| list_count(words, cx))
    }
}

impl<K: Kept> KeptList<K> {
    /// The line over the list: the choice between the lists, the search and the filters.
    fn bar(&self, window: &Window, cx: &App) -> Div {
        let switch = bar_choices(&self.switch);
        let Some(finder) = &self.finder else {
            return list_bar().child(switch).children(self.count(cx));
        };
        let finder = finder.read(cx);
        let first = vec![switch, finder.find.clone().into_any_element()];
        let room = self.table.read(cx).width(window);
        filter_bar(first, &finder.filters, self.count(cx), room, LINE)
    }
}

impl<K: Kept> Focusable for KeptList<K> {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

impl<K: Kept> Render for KeptList<K> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.bar(window, cx))
            .child(self.table.clone())
            .child(self.pages.clone())
    }
}
