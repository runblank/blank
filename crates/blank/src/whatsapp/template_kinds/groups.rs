//! The groups of templates.

use blank_protocol::{
    Nothing, call,
    whatsapp::{Part, TemplateGroup, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons};
use gpui::{
    AnyElement, App, Context, Div, Entity, IntoElement, Render, Subscription, Task, Window, div,
    prelude::*,
};

use crate::whatsapp::{
    Frame, Place, PlaceView,
    parts::{
        ColumnWidth::{Fixed, Share},
        Table, TableColumn, TableEvent, When,
        amount::count,
        ask,
    },
    templates::rows::percent,
};

/// All groups of templates.
pub struct TemplateGroups {
    frame: Frame,
    table: Entity<Table>,
    groups: Vec<TemplateGroup>,
    /// The group whose side panel is open.
    beside: Option<String>,
    reading: Option<Task<()>>,
    _heard: Subscription,
}

impl TemplateGroups {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        let table = cx.new(|cx| {
            let cells = move |row, _: &mut Window, cx: &mut App| {
                let cells = this.read_with(cx, |this, cx| this.cells(row, cx));
                cells.unwrap_or_default()
            };
            let mut table = Table::new(columns(), cells, cx);
            table.say_when_empty("No groups yet.");
            table
        });
        let heard = cx.subscribe(&table, |this, _, event, cx| match event {
            TableEvent::Picked(row) => {
                if let Some(group) = this.groups.get(*row) {
                    let name = group.name.clone();
                    this.frame.open(Place::TemplateGroup { name }, cx);
                }
            }
            TableEvent::Unmarked => this.frame.close_side(cx),
            _ => {}
        });
        let mut this = Self {
            frame,
            table,
            groups: Vec::new(),
            beside: None,
            reading: None,
            _heard: heard,
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let frame = self.frame.clone();
        let came = |this: &mut Self, groups, cx: &mut Context<Self>| {
            this.groups = groups;
            let (rows, marked) = (this.groups.len(), this.marked());
            this.table
                .update(cx, |table, cx| table.set_rows(rows, marked, false, cx));
            cx.notify();
        };
        self.reading = ask::<call::WhatsAppTemplateGroups, _>(&frame, Nothing {}, cx, came);
    }

    /// The row of the group whose side panel is open.
    fn marked(&self) -> Option<usize> {
        let name = self.beside.as_ref()?;
        self.groups.iter().position(|group| group.name == *name)
    }

    fn cells(&self, row: usize, cx: &App) -> Vec<AnyElement> {
        let Some(group) = self.groups.get(row) else {
            return Vec::new();
        };
        let read = match group.delivered {
            0 => String::new(),
            delivered => percent(group.read, delivered),
        };
        let edited = div().text_color(cx.theme().colors.soft);
        let cells = [
            div().truncate().text_name().child(group.name.clone()),
            div().child(count(group.templates.len() as u64)),
            div().child(count(group.delivered)),
            div().child(read),
            edited.child(When::at(group.edited_at).date()),
        ];
        cells.map(Div::into_any_element).into()
    }
}

fn columns() -> Vec<TableColumn> {
    let columns = [
        TableColumn::new("name", "Name", Share(1.0)).at_least(150.0),
        TableColumn::new("templates", "Templates", Fixed(72.0))
            .at_right()
            .goes(4),
        TableColumn::new("delivered", "Delivered", Fixed(72.0))
            .at_right()
            .goes(2),
        TableColumn::new("read", "Read", Fixed(52.0))
            .at_right()
            .goes(3),
        TableColumn::new("edited_at", "Last edited", Fixed(92.0))
            .at_right()
            .goes(1),
    ];
    columns.map(TableColumn::without_order).into()
}

impl PlaceView for TemplateGroups {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        let form = Place::TemplateGroupForm {
            group: None,
            templates: Vec::new(),
        };
        let new: Button = self.frame.opens("new-group", "New group", form);
        vec![new.icon(icons::PLUS).into_any_element()]
    }

    fn beside(&mut self, side: Option<&Place>, cx: &mut Context<Self>) {
        self.beside = match side {
            Some(Place::TemplateGroup { name }) => Some(name.clone()),
            _ => None,
        };
        let marked = self.marked();
        self.table.update(cx, |table, cx| table.mark(marked, cx));
        cx.notify();
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Templates) {
            self.read(cx);
        }
    }
}

impl Render for TemplateGroups {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.table.clone())
    }
}
