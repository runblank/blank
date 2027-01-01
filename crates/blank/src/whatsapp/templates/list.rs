//! The list of templates: what it holds, and what a click or a key does in it.

use blank_protocol::whatsapp::TemplateLine;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Subscription, Task, Window,
    div, prelude::*, px,
};

use super::rows::columns;
use crate::whatsapp::{
    Frame,
    parts::{Pages, PagesEvent, Table, TableEvent},
};

/// The list with its pages.
pub(super) struct TemplateList {
    pub(super) frame: Frame,
    pub(super) pages: Entity<Pages>,
    pub(super) table: Entity<Table>,
    /// The templates of the page shown.
    pub(super) rows: Vec<TemplateLine>,
    /// The page that is being read is shown from its top.
    pub(super) from_top: bool,
    pub(super) reading: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl TemplateList {
    pub(super) fn new(frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
            cx.subscribe(&pages, |this, _, _: &PagesEvent, cx| this.read(true, cx)),
            cx.subscribe(&table, |this, _, event, cx| this.asked(event, cx)),
        ];
        let mut this = Self {
            frame,
            pages,
            table,
            rows: Vec::new(),
            from_top: false,
            reading: None,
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
}

impl Focusable for TemplateList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

impl Render for TemplateList {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h(px(0.0))
            .child(self.table.clone())
            .child(self.pages.clone())
    }
}
