//! One button of a template in its form.

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextInput, icons};
use blank_whatsapp::{ButtonKind, rules::template::most_button_text};
use gpui::{Context, Div, Window, div, prelude::*, px};

use super::{TemplateForm, button_kinds::button_name, words::of_button};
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
        let label = match kind.is_reply() {
            true => "Type",
            false => "Type of action",
        };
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
            .child(
                FormCell::new(label)
                    .small()
                    .columns(1)
                    .child(button_name(kind)),
            )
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
