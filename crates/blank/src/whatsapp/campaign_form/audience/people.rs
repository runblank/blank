//! The people of one list: searched, narrowed by filters, in pages, and ticked by hand.

use std::rc::Rc;

use blank_protocol::{
    call,
    whatsapp::{Audience as Reach, AudienceList, AudienceOf, AudiencePerson},
};
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, IntoElement, Render,
    SharedString, Subscription, Task, Window, div, prelude::*, px,
};

use super::{
    AudienceFor,
    filters::{filters_offered, values_in_words},
    rows::{cells, table_columns},
};
use crate::whatsapp::{
    Frame,
    campaign_form::{
        chosen::{Chosen, Narrowed, Ticks},
        columns::Columns,
        people_words::left_out,
    },
    parts::{
        FilterEvent, FilterRow, FindEvent, FindField, Pages, PagesEvent, Table, TableEvent, Tick,
        amount::count, ask, list_count,
    },
};

/// The most values a filter offers.
const MOST_VALUES: u32 = 100;

/// The people of one list, as the window shows them.
pub struct People {
    frame: Frame,
    why: AudienceFor,
    pub(super) list: AudienceList,
    pub(super) columns: Rc<Columns>,
    pub(super) ticks: Ticks,
    pub(super) find: Entity<FindField>,
    filters: Entity<FilterRow>,
    pages: Entity<Pages>,
    pub(super) table: Entity<Table>,
    /// The people of the page shown, also the ones who can't get it.
    pub(super) rows: Vec<AudiencePerson>,
    /// Who gets it, without the rows. Missing until it was read.
    pub(super) reach: Option<Reach>,
    /// The page that is being read is shown from its top.
    from_top: bool,
    reading: Option<Task<()>>,
    values_read: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl People {
    pub fn new(
        list: AudienceList,
        why: AudienceFor,
        frame: Frame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let find = cx.new(|cx| FindField::new("Search people", window, cx).width(214.0));
        let filters = cx.new(|cx| FilterRow::new(Vec::new(), cx));
        let pages = cx.new(|cx| Pages::new(window, cx).right(16.0));
        let (cells_of, ticks_of) = (cx.weak_entity(), cx.weak_entity());
        let table = cx.new(|cx| {
            let cells = move |row: usize, _: &mut Window, cx: &mut App| {
                let people = cells_of.upgrade();
                people.map_or_else(Vec::new, |people| people.read(cx).cells_of(row, cx))
            };
            let tick = move |row: usize, cx: &App| {
                let people = ticks_of.upgrade();
                people.map_or(Tick::Empty, |people| people.read(cx).tick(row))
            };
            Table::new(Vec::new(), cells, cx)
                .sides(16.0, 20.0)
                .ticked(tick)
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
                TableEvent::Ticked(row) => this.tick_row(*row, cx),
                TableEvent::AllTicked => this.tick_all(cx),
                _ => {}
            }),
        ];
        let chosen = why.chosen_in(&list.list).cloned();
        let mut this = Self {
            frame,
            why,
            list: list.clone(),
            columns: Rc::default(),
            ticks: Ticks::default(),
            find,
            filters,
            pages,
            table,
            rows: Vec::new(),
            reach: None,
            from_top: true,
            reading: None,
            values_read: None,
            _heard: heard,
        };
        match chosen {
            Some(chosen) => {
                this.ticks = chosen.ticks;
                let narrowed = chosen.narrowed.into_iter();
                let picked = narrowed.map(|one| (one.column, one.picked)).collect();
                this.show_columns(chosen.columns, cx);
                let filters = &this.filters;
                filters.update(cx, |filters, cx| filters.set_all(picked, cx));
                this.read(true, cx);
            }
            None => this.read_list(cx),
        }
        this
    }

    /// Shows the people of another list, everybody ticked.
    pub fn open(&mut self, list: AudienceList, cx: &mut Context<Self>) {
        if self.list.list == list.list {
            return;
        }
        self.list = list;
        self.ticks = Ticks::default();
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read_list(cx);
        cx.notify();
    }

    /// Reads the columns of the list and then its people.
    fn read_list(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store() else {
            return;
        };
        let columns = Columns::read(store, &self.list, cx);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let columns = columns.await;
            this.update(cx, |this, cx| match columns {
                Some(columns) => {
                    this.show_columns(Rc::new(columns), cx);
                    this.read(true, cx);
                }
                None => tracing::warn!("the columns of a list could not be read"),
            })
            .ok();
        }));
    }

    /// The filters and the table follow the columns of the list. The rows come later.
    fn show_columns(&mut self, columns: Rc<Columns>, cx: &mut Context<Self>) {
        self.rows.clear();
        self.reach = None;
        let offered = filters_offered(&columns);
        self.filters.update(cx, |filters, cx| {
            filters.set_all(Vec::new(), cx);
            filters.set_filters(offered, cx);
        });
        let titles = table_columns(&columns);
        self.table.update(cx, |table, cx| {
            table.set_columns(titles, cx);
            table.forget_rows(cx);
        });
        self.columns = columns;
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read(true, cx);
    }

    /// Reads the page shown, and who gets it by now.
    pub(super) fn read(&mut self, from_top: bool, cx: &mut Context<Self>) {
        self.from_top |= from_top;
        let words = self.find.read(cx).words(cx).to_string();
        let page = self.pages.read(cx);
        let page = (page.offset(), page.limit());
        let chosen = self.now(cx);
        // Another list has other columns.
        let needed = self.why.chosen_in(&self.list.list);
        let needed = needed.map(|_| self.why.values.clone());
        let asked = AudienceOf {
            values: needed.unwrap_or_default(),
            all_keys: !words.is_empty(),
            search: Some(words).filter(|words| !words.is_empty()),
            everybody: true,
            ..chosen.asked(&self.why.number, self.why.template.clone(), page)
        };
        self.reading = ask::<call::WhatsAppAudience, _>(&self.frame, asked, cx, Self::came);
    }

    fn came(&mut self, mut reach: Reach, cx: &mut Context<Self>) {
        self.reading = None;
        let (pages, total) = (&self.pages, reach.people.total);
        if pages.update(cx, |pages, cx| pages.set_total(total, cx)) {
            return self.read(true, cx);
        }
        self.rows = std::mem::take(&mut reach.people.rows);
        self.reach = Some(reach);
        let (rows, from_top) = (self.rows.len(), std::mem::take(&mut self.from_top));
        self.table
            .update(cx, |table, cx| table.set_rows(rows, None, from_top, cx));
        self.show_ticks(cx);
    }

    /// Reads the values that the filter over the column `key` offers.
    fn read_values(&mut self, key: &SharedString, cx: &mut Context<Self>) {
        let mut columns = self.columns.all.iter();
        let kind = columns.find(|column| column.name == key.as_ref());
        let kind = kind.map(|column| column.kind).unwrap_or_default();
        let values = self.frame.store().and_then(|store| {
            let store = store.read(cx);
            store.values(&self.list.list, key, None, MOST_VALUES, cx)
        });
        let key = key.clone();
        self.values_read = values.map(|values| {
            cx.spawn(async move |this, cx| {
                let Ok(values) = values.await else {
                    tracing::warn!("the values of a filter could not be read");
                    return;
                };
                this.update(cx, |this, cx| {
                    let filters = &this.filters;
                    let values = values_in_words(values, kind);
                    filters.update(cx, |filters, cx| filters.set_values(&key, values, cx));
                })
                .ok();
            })
        });
    }

    /// The people as they are chosen now.
    fn now(&self, cx: &App) -> Chosen {
        let filters = self.filters.read(cx).all_picked();
        let narrowed = filters.map(|(key, picked)| {
            let mut columns = self.columns.all.iter();
            let column = columns.find(|column| column.name == key.as_ref());
            Narrowed {
                column: key.clone(),
                title: column.map_or_else(|| key.clone(), |column| column.title.clone()),
                picked: picked.clone(),
            }
        });
        Chosen {
            list: self.list.list.clone(),
            name: self.list.name.clone().into(),
            columns: self.columns.clone(),
            narrowed: narrowed.collect(),
            ticks: self.ticks.clone(),
            from: None,
        }
    }

    /// The people to take, when there is somebody.
    pub fn chosen(&self, cx: &App) -> Option<Chosen> {
        let (number, _) = self.summary()?;
        (number > 0).then(|| self.now(cx))
    }

    /// How many get it, and why others don't.
    pub fn summary(&self) -> Option<(u64, Option<String>)> {
        let reach = self.reach.as_ref()?;
        let number = match self.ticks.is_nobody() {
            true => 0,
            false => reach.gets_it,
        };
        Some((number, left_out(&reach.left_out)))
    }
}

impl People {
    fn cells_of(&self, row: usize, cx: &App) -> Vec<AnyElement> {
        let search = self.find.read(cx).words(cx);
        let row = self.rows.get(row);
        row.map_or_else(Vec::new, |row| cells(row, &self.columns, search, cx))
    }

    /// The line over the people: the search field, the filters, and how many are found.
    fn bar(&self, cx: &App) -> Div {
        // The line with the pages says it too.
        let pages = self.pages.read(cx).is_shown();
        let found = self.reach.as_ref().filter(|_| !pages);
        let found = found.map(|reach| {
            let (total, all) = (count(reach.people.total), count(reach.people.all));
            list_count(format!("{total} of {all}"), cx)
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(52.0))
            .pl(px(16.0))
            .pr(px(20.0))
            .child(self.find.clone())
            .child(self.filters.clone())
            .children(found)
    }
}

impl Focusable for People {
    /// The search field holds the keys at first.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.find.focus_handle(cx)
    }
}

impl Render for People {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.bar(cx))
            .child(self.table.clone())
            .child(self.pages.clone())
    }
}
