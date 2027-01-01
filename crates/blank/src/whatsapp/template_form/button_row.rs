//! One button of a template in its form.

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextInput, icons};
use blank_whatsapp::{ButtonKind, rules::template::most_button_text};
use gpui::{Context, Div, Window, div, prelude::*, px};

use super::{
    TemplateForm,
    button_kinds::{button_called, button_name, kind_choices},
    choice_box::choice_box,
    words::of_button,
};
use crate::whatsapp::parts::{FormCell, FormText};

impl TemplateForm {
    pub(super) fn button_row(
        &mut self,
        place: usize,
        kind: ButtonKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let remove = Button::new(("remove-button", place), "Remove button")
            .icon_only(icons::X)
            .quiet()
            .on_click(cx.listener(move |this, _, _, cx| this.remove_button(place, cx)));
        let text = self.value(
            "Button text",
            place,
            "text",
            most_button_text(kind),
            window,
            cx,
        );
        div()
            .grid()
            .grid_cols(4)
            .gap_x(px(16.0))
            .gap_y(px(10.0))
            .pb(px(16.0))
            .child(self.button_kind(place, kind, window, cx))
            .child(text)
            .child(
                div()
                    .pt(px(21.0))
                    .text_color(cx.theme().colors.soft)
                    .child(div().flex().ml(px(-8.0)).child(remove)),
            )
    }

    fn remove_button(&mut self, place: usize, cx: &mut Context<Self>) {
        if place < self.template.buttons.len() {
            self.template.buttons.remove(place);
            self.mistakes.forget("buttons.");
            self.buttons_changed(cx);
        }
    }

    /// The field that says which kind it is, with the kinds of its group in a menu.
    fn button_kind(
        &mut self,
        place: usize,
        kind: ButtonKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let at = of_button(place, "kind");
        let take = move |this: &mut Self, name: &str, cx: &mut Context<Self>| {
            this.change_kind(place, name, cx);
        };
        let menu = self.menu(&at, 30.0, take, window, cx);
        let (toggle, up) = (menu.clone(), menu.read(cx).is_open());
        let bad = self.mistakes.is_bad(&at);
        let field = choice_box(at.clone(), button_name(kind), bad, up, cx).on_click(cx.listener(
            move |this, click, window, cx| {
                let lines = kind_choices(&this.template, Some(place), kind.is_reply());
                toggle.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
            },
        ));
        let label = match kind.is_reply() {
            true => "Type",
            false => "Type of action",
        };
        self.cell(label, &at, cx)
            .small()
            .columns(1)
            .child(div().relative().child(field).child(menu))
    }

    fn change_kind(&mut self, place: usize, name: &str, cx: &mut Context<Self>) {
        let Some((kind, now)) = button_called(name).zip(self.template.buttons.get(place)) else {
            return;
        };
        // Words that Meta gave the button before don't belong to the next one.
        let text = match now.kind.own_text() {
            None if kind.is_reply() || now.text.chars().count() <= most_button_text(kind) => {
                now.text.clone()
            }
            _ => String::new(),
        };
        self.template.buttons[place] = self.new_button(kind, text);
        self.mistakes.reached(&of_button(place, "kind"));
        self.buttons_changed(cx);
    }

    /// A field for one value of a button. Words that are Meta's own can't be changed.
    fn value(
        &mut self,
        label: &'static str,
        place: usize,
        field: &str,
        max: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let at = of_button(place, field);
        let button = self.template.buttons.get(place);
        let own = button.is_some_and(|button| button.kind.own_text().is_some());
        let input = self.line(
            &at,
            |window, cx| {
                let set_up = |input: TextInput| input.with_max_length(max);
                FormText::with_input(window, cx, set_up).count_to(max)
            },
            window,
            cx,
        );
        if own && field == "text" {
            input.update(cx, |input, cx| input.set_disabled(true, cx));
        }
        self.cell(label, &at, cx).small().child(input)
    }
}
