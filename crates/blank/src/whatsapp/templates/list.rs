//! The list of templates: what it holds, and what a click or a key does in it.

use blank_protocol::whatsapp::TemplateLine;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, SharedString, Subscription,
    Task, Window, div, prelude::*, px,
};

use super::{
    bar::filters_offered, find_place::EDITED, more::menu, picking::Picking, rows::columns,
};
use crate::whatsapp::{
    Frame, Place, TemplateKey,
    parts::{
        FilterEvent, FilterRow, FindEvent, FindField, Menu, MenuEvent, Pages, PagesEvent, Table,
        TableEvent,
    },
};

/// How wide the search field is, alone and with a side panel beside the list.
const FIND_WIDTH: (f32, f32) = (252.0, 204.0);

/// What is known of all templates, whatever is searched.
#[derive(Clone, Copy)]
pub(super) struct Known {
    /// How many the search and the filters leave, and how many there are.
    pub total: u64,
    pub all: u64,
    /// How many Meta allows, or 0 until Meta has said.
    pub most: u64,
    /// When the list was last read from Meta.
    pub read_at: Option<i64>,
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
    /// The template whose panel stands beside the list.
    pub(super) beside: Option<TemplateKey>,
    /// The next page was reached with the keys: whether its first row is marked, or its last.
    pub(super) toward: Option<bool>,
    /// The page that is being read is shown from its top.
    pub(super) from_top: bool,
    /// The menu under the dots of the title row.
    pub(super) menu: Entity<Menu>,
    /// Several templates are being picked.
    pub(super) picking: Option<Picking>,
    pub(super) question_focus: FocusHandle,
    /// What was asked last was not done, and why.
    pub(super) refused: Option<SharedString>,
    /// Blank tries to reach Meta again.
    pub(super) trying: Option<Task<()>>,
    pub(super) reading: Option<Task<()>>,
    pub(super) values_read: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl TemplateList {
    pub(super) fn new(
        frame: Frame,
        beside: Option<TemplateKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let find = cx.new(|cx| FindField::new("Search templates", window, cx).gives_way());
        let filters = cx.new(|cx| FilterRow::new(filters_offered(), cx).wraps());
        let pages = cx.new(|cx| Pages::new(window, cx));
        let list = cx.weak_entity();
        let table = cx.new(|cx| {
            let cells = move |row: usize, _: &mut Window, cx: &mut App| {
                list.upgrade()
                    .map(|list| list.read(cx).cells(row, cx))
                    .unwrap_or_default()
            };
            Table::new(columns(false), cells, cx).ordered_by(EDITED, true)
        });
        let menu = menu(window, cx);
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
            cx.subscribe(&menu, |this, _, MenuEvent::Taken(key), cx| {
                this.taken(key, cx)
            }),
        ];
        let mut this = Self {
            frame,
            find,
            filters,
            pages,
            table,
            rows: Vec::new(),
            known: None,
            beside: None,
            toward: None,
            from_top: false,
            menu,
            picking: None,
            question_focus: cx.focus_handle(),
            refused: None,
            trying: None,
            reading: None,
            values_read: None,
            _heard: heard,
        };
        this.stand_beside(beside, cx);
        if this.reading.is_none() {
            this.read(true, cx);
        }
        this
    }

    /// What the table asks for.
    fn asked(&mut self, event: &TableEvent, cx: &mut Context<Self>) {
        match event {
            TableEvent::Ordered(_) => self.search(cx),
            TableEvent::Picked(row) => self.open_row(*row, cx),
            TableEvent::Unmarked => self.frame.close_side(cx),
            TableEvent::PastEnd(down) => {
                let before = self.pages.read(cx).offset();
                let down = *down;
                self.pages.update(cx, |pages, cx| pages.turn(down, cx));
                if self.pages.read(cx).offset() != before {
                    self.toward = Some(down);
                }
            }
            TableEvent::Ticked(row) => self.tick_row(*row, cx),
            TableEvent::AllTicked => {}
        }
    }

    /// Opens the panel of a row.
    pub(super) fn open_row(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(line) = self.rows.get(row) {
            let template = key_of(line);
            self.frame.open(Place::Template { template }, cx);
        }
    }

    /// Takes which template stands beside the list now: marks its row and makes room.
    pub(super) fn stand_beside(&mut self, beside: Option<TemplateKey>, cx: &mut Context<Self>) {
        let open = beside.is_some();
        if open {
            self.stop_picking(cx);
            self.refused = None;
        }
        self.beside = beside;
        let width = if open { FIND_WIDTH.1 } else { FIND_WIDTH.0 };
        self.find.update(cx, |find, cx| find.set_width(width, cx));
        let marked = self.marked();
        self.table.update(cx, |table, cx| {
            table.set_columns(columns(open), cx);
            table.mark(marked, cx);
        });
        if open && marked.is_none() {
            self.find_place(cx);
        }
        cx.notify();
    }

    /// The row of the template whose panel stands beside the list.
    pub(super) fn marked(&self) -> Option<usize> {
        let beside = self.beside.as_ref()?;
        self.rows.iter().position(|line| key_of(line) == *beside)
    }

    /// Closes what is open over the list, or ends picking. Returns whether there was anything.
    pub(super) fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        if self.menu.read(cx).is_open() {
            self.menu.update(cx, |menu, cx| menu.close(cx));
            return true;
        }
        if self.close_question(cx) || self.refused.take().is_some() {
            return true;
        }
        let picking = self.picking.is_some();
        self.stop_picking(cx);
        picking
    }
}

/// The name and the language of the template on a row.
pub(super) fn key_of(line: &TemplateLine) -> TemplateKey {
    TemplateKey {
        name: line.name.clone(),
        language: line.language.clone(),
    }
}

impl Focusable for TemplateList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

impl Render for TemplateList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h(px(0.0))
            .children(self.notice(cx))
            .child(self.bar(window, cx))
            .children(self.picking_box(cx))
            .child(self.table.clone())
            .child(self.pages.clone())
    }
}
