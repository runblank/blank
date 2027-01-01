//! The list of templates: what it holds, and what a click or a key does in it.

use blank_protocol::whatsapp::TemplateLine;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Subscription, Task, Window,
    div, prelude::*, px,
};

use super::{bar::filters_offered, rows::columns};
use crate::whatsapp::{
    Frame,
    parts::{FilterEvent, FilterRow, FindEvent, FindField, Pages, PagesEvent, Table, TableEvent},
};

/// How wide the search field is.
const FIND_WIDTH: f32 = 252.0;

/// What is known of all templates, whatever is searched.
#[derive(Clone, Copy)]
pub(super) struct Known {
    /// How many the search and the filters leave, and how many there are.
    pub total: u64,
    pub all: u64,
    /// How many Meta allows, or 0 until Meta has said.
    pub most: u64,
}

/// The list with its search field, filters and pages.
pub(super) struct TemplateList {
    pub(super) frame: Frame,
    pub(super) find: Entity<FindField>,
    pub(super) filters: Entity<FilterRow>,
    pub(super) pages: Entity<Pages>,
    pub(super) table: Entity<Table>,
    /// The templates of the page shown.
    pub(super) rows: Vec<TemplateLine>,
    /// Missing until the first page was read.
    pub(super) known: Option<Known>,
    /// The page that is being read is shown from its top.
    pub(super) from_top: bool,
    pub(super) reading: Option<Task<()>>,
    pub(super) values_read: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl TemplateList {
    pub(super) fn new(frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| FindField::new("Search templates", window, cx).width(FIND_WIDTH));
        let filters = cx.new(|cx| FilterRow::new(filters_offered(), cx).wraps());
        let pages = cx.new(|cx| Pages::new(window, cx));
        let list = cx.weak_entity();
        let table = cx.new(|cx| {
            let cells = move |row: usize, _: &mut Window, cx: &mut App| {
                list.upgrade()
                    .map(|list| list.read(cx).cells(row, cx))
                    .unwrap_or_default()
            };
            Table::new(columns(), cells, cx).ordered_by("edited_at", true)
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
            values_read: None,
            _heard: heard,
        };
        this.read(true, cx);
        this
    }

    /// What the table asks for.
    fn asked(&mut self, event: &TableEvent, cx: &mut Context<Self>) {
        if let TableEvent::Ordered(_) = event {
            self.search(cx);
        }
    }

    /// Closes the filter that is open. Returns whether one was.
    pub(super) fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        self.filters.update(cx, |filters, cx| filters.dismiss(cx))
    }
}

impl Focusable for TemplateList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

impl Render for TemplateList {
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
