//! The commands of a number, which a customer finds by typing a slash.

use blank_protocol::whatsapp::Command;
use blank_ui::{Button, icons};
use blank_whatsapp::{
    ChatCommand,
    rules::links::{LONGEST_COMMAND, LONGEST_COMMAND_TEXT, MOST_COMMANDS},
};
use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Render,
    Subscription, Window, div, prelude::*, px,
};

use super::questions::add_button;
use crate::whatsapp::parts::{FormFieldEvent, FormText};

/// How wide the field of a command's name is.
const NAME_WIDTH: f32 = 190.0;

/// The fields of the commands, with a cross beside each and "Add command" under them. It tells
/// what its fields tell.
pub struct Commands {
    rows: Vec<Row>,
}

/// One command.
struct Row {
    name: Entity<FormText>,
    does: Entity<FormText>,
    _heard: [Subscription; 2],
}

impl EventEmitter<FormFieldEvent> for Commands {}

/// The place of one of the two fields of a command. In a narrow room both give way.
fn half() -> Div {
    div().min_w_0().flex_shrink(1.0).flex_basis(px(NAME_WIDTH))
}

impl Commands {
    pub fn new(commands: &[Command], window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self { rows: Vec::new() };
        for command in commands {
            this.add(&command.name, &command.does, window, cx);
        }
        this
    }

    fn add(&mut self, name: &str, does: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| {
            let field = FormText::with_input(window, cx, |it| it.with_max_length(LONGEST_COMMAND));
            let mut field = field.starts_with("/");
            field.set_text(name, cx);
            field
        });
        let does = cx.new(|cx| {
            let most = LONGEST_COMMAND_TEXT;
            let mut field = FormText::with_input(window, cx, |it| it.with_max_length(most));
            field.set_text(does, cx);
            field
        });
        let after = does.clone();
        let heard = [
            cx.subscribe_in(&name, window, move |_, _, event, window, cx| {
                let next = after.read(cx);
                // Whoever has only written the name is on the way to the next field, unless
                // they went somewhere else.
                let goes_on = next.text(cx).is_empty()
                    && match event {
                        FormFieldEvent::Left => next.focus_handle(cx).is_focused(window),
                        event => *event != FormFieldEvent::Changed,
                    };
                if !goes_on {
                    cx.emit(*event);
                }
                cx.notify();
            }),
            cx.subscribe(&does, |_, _, event, cx| {
                cx.emit(*event);
                cx.notify();
            }),
        ];
        self.rows.push(Row {
            name,
            does,
            _heard: heard,
        });
    }

    fn remove(&mut self, name: &Entity<FormText>, cx: &mut Context<Self>) {
        self.rows.retain(|row| row.name != *name);
        cx.emit(FormFieldEvent::Changed);
        cx.emit(FormFieldEvent::Paused);
        cx.notify();
    }

    /// What stands in the fields, without the empty lines.
    pub fn written(&self, cx: &App) -> Vec<ChatCommand> {
        let text = |field: &Entity<FormText>| field.read(cx).text(cx).trim().to_string();
        let rows = self.rows.iter().map(|row| ChatCommand {
            name: text(&row.name).trim_start_matches('/').to_string(),
            does: text(&row.does),
        });
        rows.filter(|command| !command.name.is_empty() || !command.does.is_empty())
            .collect()
    }

    /// Marks the fields red.
    pub fn set_bad(&self, bad: bool, cx: &mut Context<Self>) {
        for field in self.rows.iter().flat_map(|row| [&row.name, &row.does]) {
            field.update(cx, |field, cx| field.set_bad(bad, cx));
        }
    }

    /// What holds the keyboard in the first command.
    pub fn first(&self, cx: &App) -> Option<FocusHandle> {
        self.rows.first().map(|row| row.name.focus_handle(cx))
    }
}

impl Render for Commands {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let add = add_button("add-command", "Add command").on_click(cx.listener(
            |this, _, window, cx| {
                this.add("", "", window, cx);
                if let Some(row) = this.rows.last() {
                    window.focus(&row.name.focus_handle(cx), cx);
                }
                cx.notify();
            },
        ));
        let rows = self.rows.iter().enumerate().map(|(at, row)| {
            let name = row.name.clone();
            let remove = Button::new(("remove-command", at), "")
                .quiet()
                .icon_only(icons::X)
                .on_click(cx.listener(move |this, _, _, cx| this.remove(&name, cx)));
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(half().child(row.name.clone()))
                .child(half().flex_grow(1.0).child(row.does.clone()))
                .child(div().flex_none().ml(px(-8.0)).mr(px(8.0)).child(remove))
        });
        let rows: Vec<_> = rows.collect();
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(rows)
            .when(self.rows.len() < MOST_COMMANDS, |this| {
                this.child(div().flex().ml(px(-8.0)).child(add))
            })
    }
}
