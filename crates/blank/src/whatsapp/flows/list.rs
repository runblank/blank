//! The list of flows: what it holds, and what a click or a key does in it.

use blank_core::{ListQuery, SortBy};
use blank_protocol::{
    call,
    whatsapp::{FlowLine, ListOf, Listed, MOST_ROWS},
};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, Render, Subscription, Task, Window, prelude::*,
};

use super::rows::{EDITED, columns};
use crate::whatsapp::{
    Frame, Place,
    parts::{Table, TableEvent, ask},
};

/// The list.
pub(super) struct FlowList {
    frame: Frame,
    table: Entity<Table>,
    /// The flows shown.
    pub(super) rows: Vec<FlowLine>,
    reading: Option<Task<()>>,
    _heard: Subscription,
}

impl FlowList {
    pub(super) fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let list = cx.weak_entity();
        let table = cx.new(|cx| {
            let cells = move |row: usize, _: &mut Window, cx: &mut App| {
                let list = list.upgrade();
                list.map(|list| list.read(cx).cells(row, cx))
                    .unwrap_or_default()
            };
            Table::new(columns(), cells, cx).ordered_by(EDITED, true)
        });
        let heard = cx.subscribe(&table, |this, _, event, cx| this.asked(event, cx));
        let mut this = Self {
            frame,
            table,
            rows: Vec::new(),
            reading: None,
            _heard: heard,
        };
        this.read(cx);
        this
    }

    /// What the table asks for.
    fn asked(&mut self, event: &TableEvent, cx: &mut Context<Self>) {
        match event {
            TableEvent::Ordered(_) => self.read(cx),
            TableEvent::Picked(row) => self.open_row(*row, cx),
            TableEvent::PastEnd(_)
            | TableEvent::Unmarked
            | TableEvent::Ticked(_)
            | TableEvent::AllTicked => {}
        }
    }

    /// Opens the panel of a row.
    fn open_row(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(line) = self.rows.get(row) {
            let flow = line.name.clone();
            self.frame.open(Place::Flow { flow }, cx);
        }
    }

    /// Reads the flows in the order of the table.
    fn read(&mut self, cx: &mut Context<Self>) {
        let order = self.table.read(cx).order();
        let sort = order.map(|order| SortBy {
            column: order.key.to_string(),
            descending: order.falls,
        });
        let asked = ListOf {
            find: ListQuery {
                sort,
                ..ListQuery::default()
            },
            count: MOST_ROWS,
            ..ListOf::default()
        };
        let frame = self.frame.clone();
        self.reading = ask::<call::WhatsAppFlows, _>(&frame, asked, cx, |this, page, cx| {
            this.came(page, cx);
        });
    }

    /// Takes the flows that were read.
    fn came(&mut self, page: Listed<FlowLine>, cx: &mut Context<Self>) {
        self.rows = page.rows;
        let rows = self.rows.len();
        self.table.update(cx, |table, cx| {
            table.say_when_empty("No flows yet.");
            table.set_rows(rows, None, true, cx);
        });
        cx.notify();
    }
}

impl Focusable for FlowList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

impl Render for FlowList {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.table.clone()
    }
}
