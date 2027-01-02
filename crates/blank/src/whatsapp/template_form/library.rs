//! Meta's library of ready templates.

use blank_protocol::{
    call,
    whatsapp::{ListName, Listed, ReadyTemplate},
};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{
    AnyElement, App, Context, Div, Entity, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*, px,
};

use super::asking::{TRY_AGAIN, ask, try_to_ask};
use crate::{
    list_choices::grouped,
    whatsapp::{
        Frame, Place, PlaceView,
        parts::{
            ColumnWidth::{Fixed, Share},
            Filter, FilterEvent, FilterRow, FindEvent, FindField, Pages, PagesEvent, Table,
            TableColumn, TableEvent, TableOrder, filter_bar, found, list_asked, list_count,
            query_asked, values_asked, values_offered,
        },
    },
};

/// The room the line over the list needs without how many there are.
const LINE: f32 = 500.0;

/// The width of the search field, alone and beside a side panel.
const FIND_WIDTH: f32 = 252.0;
const FIND_WIDTH_BESIDE: f32 = 204.0;

/// All ready templates.
pub struct TemplateLibrary {
    frame: Frame,
    /// Made when the list is drawn first, because they belong to a window.
    parts: Option<Parts>,
    read: Option<Listed<ReadyTemplate>>,
    /// Counts what was asked, so that an older answer doesn't replace a newer one.
    asked: usize,
    /// Waits to ask again, while Meta can't be reached.
    again: Option<Task<()>>,
    /// The ready template whose side panel is open.
    beside: Option<String>,
}

/// What the list consists of.
struct Parts {
    find: Entity<FindField>,
    filters: Entity<FilterRow>,
    table: Entity<Table>,
    pages: Entity<Pages>,
    _heard: [Subscription; 4],
}

impl TemplateLibrary {
    pub fn new(frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            parts: None,
            read: None,
            asked: 0,
            again: None,
            beside: None,
        }
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| {
            FindField::new("Search the library", window, cx)
                .width(FIND_WIDTH)
                .gives_way()
        });
        let filters = [
            ("topic", "Topic"),
            ("use_case", "Use case"),
            ("industries", "Industry"),
        ];
        let filters = filters.map(|(key, title)| Filter::values(key, title));
        let filters = cx.new(|cx| FilterRow::new(filters.to_vec(), cx).wraps());
        let this = cx.weak_entity();
        let table = cx.new(|cx| {
            let cells = move |at, _: &mut Window, cx: &mut App| {
                let cells = this.read_with(cx, |this, cx| this.cells(at, cx));
                cells.unwrap_or_default()
            };
            Table::new(columns(false), cells, cx)
        });
        let pages = cx.new(|cx| Pages::new(window, cx));
        let heard = [
            cx.subscribe(&find, |this, _, event, cx| {
                if matches!(event, FindEvent::Changed) {
                    this.search(cx);
                }
            }),
            cx.subscribe(&filters, |this, _, event, cx| match event {
                FilterEvent::Opened(key) => this.read_values(key.clone(), cx),
                FilterEvent::Changed => this.search(cx),
            }),
            cx.subscribe(&table, |this, _, event, cx| this.table_said(event, cx)),
            cx.subscribe(&pages, |this, _, _: &PagesEvent, cx| this.read_page(cx)),
        ];
        self.parts = Some(Parts {
            find,
            filters,
            table,
            pages,
            _heard: heard,
        });
        self.fit(cx);
        self.read_page(cx);
    }

    fn table_said(&mut self, event: &TableEvent, cx: &mut Context<Self>) {
        match event {
            TableEvent::Picked(at) => {
                let row = self.read.as_ref().and_then(|read| read.rows.get(*at));
                if let Some(ready) = row {
                    let name = ready.template.name.clone();
                    self.frame.open(Place::ReadyTemplate { name }, cx);
                }
            }
            TableEvent::Unmarked => self.frame.close_side(cx),
            TableEvent::PastEnd(forward) => {
                if let Some(parts) = &self.parts {
                    parts.pages.update(cx, |pages, cx| pages.turn(*forward, cx));
                }
            }
            _ => {}
        }
    }

    /// Reads the first page of what is searched and filtered now.
    fn search(&mut self, cx: &mut Context<Self>) {
        if let Some(parts) = &self.parts {
            parts.pages.update(cx, |pages, cx| pages.restart(cx));
        }
        self.read_page(cx);
    }

    /// Reads the page shown, from its top.
    fn read_page(&mut self, cx: &mut Context<Self>) {
        let Some(parts) = &self.parts else {
            return;
        };
        let by_name = TableOrder {
            key: "name".into(),
            falls: false,
        };
        let query = query_asked(&parts.find, &parts.filters, None, cx);
        let asked = list_asked(query, Some(&by_name), &parts.pages, cx);
        self.asked += 1;
        let turn = self.asked;
        try_to_ask::<call::WhatsAppReadyTemplates, _>(
            &self.frame,
            asked,
            cx,
            move |this, read, cx| {
                if this.asked != turn {
                    return;
                }
                this.again = None;
                match read {
                    Some(read) => this.came(read, cx),
                    None => this.wait_for_meta(cx),
                }
            },
        );
    }

    /// Asks again in a while. What was read before stays.
    fn wait_for_meta(&mut self, cx: &mut Context<Self>) {
        self.again = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TRY_AGAIN).await;
            this.update(cx, |this, cx| this.read_page(cx)).ok();
        }));
        cx.notify();
    }

    fn came(&mut self, read: Listed<ReadyTemplate>, cx: &mut Context<Self>) {
        let (rows, total) = (read.rows.len(), read.total);
        self.read = Some(read);
        let marked = self.row_beside();
        let Some(parts) = &self.parts else {
            return;
        };
        if parts
            .pages
            .update(cx, |pages, cx| pages.set_total(total, cx))
        {
            return self.read_page(cx);
        }
        let table = &parts.table;
        table.update(cx, |table, cx| table.set_rows(rows, marked, true, cx));
        cx.notify();
    }

    /// Reads the values the filter `key` offers.
    fn read_values(&mut self, key: SharedString, cx: &mut Context<Self>) {
        let Some(parts) = &self.parts else {
            return;
        };
        let query = query_asked(&parts.find, &parts.filters, Some(&key), cx);
        let asked = values_asked(ListName::ReadyTemplates, &key, query);
        ask::<call::WhatsAppValues, _>(&self.frame, asked, cx, move |this, values, cx| {
            let values = values_offered(values, |value| value.to_string().into());
            if let Some(parts) = &this.parts {
                let filters = &parts.filters;
                filters.update(cx, |filters, cx| filters.set_values(&key, values, cx));
            }
        });
    }

    /// The row of the template whose side panel is open.
    fn row_beside(&self) -> Option<usize> {
        let (name, read) = (self.beside.as_ref()?, self.read.as_ref()?);
        read.rows
            .iter()
            .position(|ready| ready.template.name == *name)
    }

    /// Leaves room for the side panel while one is open.
    fn fit(&self, cx: &mut Context<Self>) {
        let Some(parts) = &self.parts else {
            return;
        };
        let narrow = self.beside.is_some();
        let width = if narrow {
            FIND_WIDTH_BESIDE
        } else {
            FIND_WIDTH
        };
        parts.find.update(cx, |find, cx| find.set_width(width, cx));
        let marked = self.row_beside();
        parts.table.update(cx, |table, cx| {
            table.set_columns(columns(narrow), cx);
            table.mark(marked, cx);
        });
    }

    fn cells(&self, at: usize, cx: &App) -> Vec<AnyElement> {
        let row = self.read.as_ref().and_then(|read| read.rows.get(at));
        let Some((ready, parts)) = row.zip(self.parts.as_ref()) else {
            return Vec::new();
        };
        let search = parts.find.read(cx).words(cx);
        let cell = |words: String| div().truncate().child(found(words, search, cx));
        let name = cell(ready.template.name.clone()).text_name();
        let use_case = cell(ready.use_case.clone());
        let message = self.beside.is_none().then(|| {
            let lines = ready.template.body.lines().map(str::trim);
            let lines: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
            cell(lines.join(" ").replace('*', "")).text_color(cx.theme().colors.soft)
        });
        let cells = [Some(name), message, Some(use_case)];
        let cells = cells.into_iter().flatten();
        cells.map(Div::into_any_element).collect()
    }

    /// How many templates there are, and how many of them the search and the filters leave.
    fn count(&self, parts: &Parts, cx: &App) -> Option<Div> {
        let read = self
            .read
            .as_ref()
            .filter(|_| !parts.pages.read(cx).is_shown())?;
        let (total, all) = (grouped(read.total), grouped(read.all));
        let words = match read.total == read.all {
            true => format!("{all} templates"),
            false => format!("{total} of {all}"),
        };
        Some(list_count(words, cx))
    }
}

/// The columns. The message leaves its room to the side panel.
fn columns(narrow: bool) -> Vec<TableColumn> {
    let columns = match narrow {
        true => vec![
            TableColumn::new("name", "Name", Share(1.3)).at_least(150.0),
            TableColumn::new("use_case", "Use case", Share(1.0))
                .at_least(90.0)
                .goes(1),
        ],
        false => vec![
            TableColumn::new("name", "Name", Fixed(240.0)),
            TableColumn::new("body", "Message", Share(1.0)).at_least(120.0),
            TableColumn::new("use_case", "Use case", Fixed(190.0)).goes(1),
        ],
    };
    let columns = columns.into_iter();
    columns.map(TableColumn::without_order).collect()
}

impl PlaceView for TemplateLibrary {
    fn beside(&mut self, side: Option<&Place>, cx: &mut Context<Self>) {
        self.beside = match side {
            Some(Place::ReadyTemplate { name }) => Some(name.clone()),
            _ => None,
        };
        self.fit(cx);
        cx.notify();
    }
}

impl Render for TemplateLibrary {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.parts.is_none() {
            self.make(window, cx);
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .children(self.parts.as_ref().map(|parts| {
                let find = vec![parts.find.clone().into_any_element()];
                let room = parts.table.read(cx).width(window);
                filter_bar(find, &parts.filters, self.count(parts, cx), room, LINE)
            }))
            .children(self.again.as_ref().map(|_| {
                div()
                    .flex_none()
                    .px(px(26.0))
                    .pb(px(8.0))
                    .text_meta()
                    .text_color(cx.theme().colors.soft)
                    .child("Can't reach Meta. Trying again.")
            }))
            .children(self.parts.as_ref().map(|parts| parts.table.clone()))
            .children(self.parts.as_ref().map(|parts| parts.pages.clone()))
    }
}
