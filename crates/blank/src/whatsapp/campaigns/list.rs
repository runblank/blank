//! The list of campaigns: what it holds, and what a click or a key does in it.

use blank_protocol::whatsapp::{CampaignLine, CampaignTab, Listed};
use blank_ui::{Segmented, SegmentedEvent};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Subscription, Task, Window,
    div, prelude::*, px,
};

use super::{
    bar::{filters_offered, tab_name, tab_named, tabs},
    rows::columns,
};
use crate::whatsapp::{
    Frame,
    parts::{
        FilterEvent, FilterRow, FindEvent, FindField, Pages, PagesEvent, Table, TableEvent,
        TableOrder,
    },
};

/// How many campaigns the search and the filters leave in a tab, and how many it has.
#[derive(Clone, Copy)]
pub(super) struct Known {
    pub total: u64,
    pub all: u64,
}

/// The list with its search field, tabs, filters and pages.
pub(super) struct CampaignList {
    pub(super) frame: Frame,
    pub(super) tab: CampaignTab,
    pub(super) find: Entity<FindField>,
    pub(super) tabs: Entity<Segmented>,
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
    /// How many wait for their time and how many are drafts, as the tabs say.
    pub(super) counted: Option<(u64, u64)>,
    _heard: Vec<Subscription>,
}

/// The order a tab is in at first: the newest day, the next one to come, or by name.
fn first_order(tab: CampaignTab) -> TableOrder {
    let (key, falls) = match tab {
        CampaignTab::All | CampaignTab::Sent => ("goes_out_at", true),
        CampaignTab::Scheduled => ("goes_out_at", false),
        CampaignTab::Drafts => ("name", false),
    };
    TableOrder {
        key: key.into(),
        falls,
    }
}

impl CampaignList {
    pub(super) fn new(frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tab = CampaignTab::All;
        let find = cx.new(|cx| FindField::new("Search campaigns", window, cx));
        let tabs = tabs(tab, cx);
        let filters = cx.new(|cx| FilterRow::new(filters_offered(tab), cx).wraps());
        let pages = cx.new(|cx| Pages::new(window, cx));
        let list = cx.weak_entity();
        let table = cx.new(|cx| {
            let cells = move |row: usize, _: &mut Window, cx: &mut App| {
                let list = list.upgrade();
                list.map(|list| list.read(cx).cells(row, cx))
                    .unwrap_or_default()
            };
            Table::new(columns(tab), cells, cx)
        });
        let mut heard = vec![
            cx.subscribe(&find, |this, _, event, cx| {
                if *event == FindEvent::Changed {
                    this.search(cx);
                }
            }),
            cx.subscribe_in(&tabs, window, |this, _, event, window, cx| {
                let SegmentedEvent::Picked(name) = event;
                if let Some(tab) = tab_named(name) {
                    window.focus(&this.table.focus_handle(cx), cx);
                    this.show_tab(tab, cx);
                }
            }),
            cx.subscribe(&filters, |this, _, event, cx| match event {
                FilterEvent::Opened(key) => this.read_values(key, cx),
                FilterEvent::Changed => this.search(cx),
            }),
            cx.subscribe(&pages, |this, _, _: &PagesEvent, cx| this.read(true, cx)),
            cx.subscribe(&table, |this, _, event, cx| this.asked(event, cx)),
        ];
        let store = frame.store();
        heard.extend(store.map(|store| cx.observe(store, |this, _, cx| this.count_tabs(cx))));
        let mut this = Self {
            frame,
            tab,
            find,
            tabs,
            filters,
            pages,
            table,
            rows: Vec::new(),
            known: None,
            from_top: false,
            reading: None,
            stale: false,
            values_read: None,
            counted: None,
            _heard: heard,
        };
        this.count_tabs(cx);
        this.show_tab(tab, cx);
        this
    }

    /// Shows a tab from its start, with nothing searched or filtered.
    pub(super) fn show_tab(&mut self, tab: CampaignTab, cx: &mut Context<Self>) {
        self.tab = tab;
        let name = tab_name(tab).into();
        self.tabs
            .update(cx, |tabs, cx| tabs.set_chosen(Some(name), cx));
        self.find.update(cx, |find, cx| find.set_words("", cx));
        self.filters.update(cx, |filters, cx| {
            // Nothing stays picked for a filter that was gone.
            filters.set_filters(Vec::new(), cx);
            filters.set_filters(filters_offered(tab), cx);
        });
        self.table.update(cx, |table, cx| {
            table.set_columns(columns(tab), cx);
            table.set_order(first_order(tab), cx);
        });
        self.search(cx);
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
        let words = self.words_when_empty();
        self.table.update(cx, |table, cx| {
            table.say_when_empty(words);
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
