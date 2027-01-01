//! One button of a template in its form.

use blank_theme::ActiveTheme;
use blank_ui::{Button, PickChoice, TextInput, icons};
use blank_whatsapp::{
    ButtonKind,
    rules::{
        address::{COUNTRIES, LONGEST_ADDRESS},
        template::{LONGEST_CODE, most_button_text},
        text::written,
    },
};
use gpui::{AnyElement, Context, Div, Window, div, prelude::*, px};

use super::{
    TemplateForm,
    button_kinds::{button_called, button_name, kind_choices},
    choice_box::choice_box,
    fields::{Field, Offer},
    words::of_button,
};
use crate::whatsapp::parts::{FormCell, FormText};

/// The most characters a phone number is written with.
pub const LONGEST_PHONE: usize = 20;

impl TemplateForm {
    pub(super) fn button_row(
        &mut self,
        place: usize,
        kind: ButtonKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let behind = match kind {
            ButtonKind::Website => self.website(place, window, cx),
            ButtonKind::PhoneNumber => self.phone_number(place, window, cx),
            ButtonKind::Flow => self.flow(place, window, cx),
            ButtonKind::CopyCode => {
                let code = self.value(
                    "Sample offer code",
                    place,
                    "value",
                    LONGEST_CODE,
                    window,
                    cx,
                );
                vec![gap(), code.into_any_element()]
            }
            _ => Vec::new(),
        };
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
            .children(behind)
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
        let take = move |this: &mut Self, name: &str, _: &mut Window, cx: &mut Context<Self>| {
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

    fn website(
        &mut self,
        place: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let dynamic = self.template.buttons[place].dynamic;
        let choices = ["Static", "Dynamic"].map(|name| PickChoice::new(name, name));
        let list = self.pick(
            &of_button(place, "dynamic"),
            Offer::new(choices, if dynamic { "Dynamic" } else { "Static" }),
            move |this, key, cx| {
                if let Some(button) = this.template.buttons.get_mut(place) {
                    button.dynamic = key == "Dynamic";
                    this.changed(cx);
                }
            },
            window,
            cx,
        );
        let address = of_button(place, "value");
        let url = self.value("Website URL", place, "value", LONGEST_ADDRESS, window, cx);
        if let Some((Field::Line(line), _)) = self.fields.get(&address) {
            let tag = dynamic.then(|| written("1").into());
            line.update(cx, |line, cx| line.set_before(tag, cx));
        }
        let url_type = FormCell::new("URL type").small().columns(1).child(list);
        let mut cells = vec![
            url_type.into_any_element(),
            url.columns(3).into_any_element(),
        ];
        if dynamic {
            let sample = self.value("Sample URL", place, "sample", LONGEST_ADDRESS, window, cx);
            cells.extend([gap(), sample.columns(3).into_any_element()]);
        }
        cells
    }

    fn phone_number(
        &mut self,
        place: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let choices = COUNTRIES.iter().map(|country| {
            PickChoice::new(country.code, format!("{} +{}", country.name, country.code))
        });
        let chosen = self.template.buttons[place].country.clone();
        let list = self.pick(
            &of_button(place, "country"),
            Offer::new(choices, chosen),
            move |this, key, cx| {
                if let Some(button) = this.template.buttons.get_mut(place) {
                    button.country = key.to_string();
                    this.changed(cx);
                }
            },
            window,
            cx,
        );
        let country = FormCell::new("Country").small().columns(1).child(list);
        let number = self.value("Phone number", place, "value", LONGEST_PHONE, window, cx);
        vec![country.into_any_element(), number.into_any_element()]
    }

    fn flow(
        &mut self,
        place: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let at = of_button(place, "value");
        let flows = self.beside.flows.iter().flatten();
        let choices = flows.map(|name| PickChoice::new(name.clone(), name.clone()));
        let chosen = self.template.buttons[place].value.clone();
        let list = self.pick(
            &at,
            Offer::new(choices, chosen).empty("Choose a flow"),
            move |this, key, cx| this.take_flow(place, key, cx),
            window,
            cx,
        );
        let cell = self.cell("Flow", &at, cx).small().child(list);
        vec![gap(), cell.into_any_element()]
    }
}

/// An empty cell, one column wide.
fn gap() -> AnyElement {
    div().into_any_element()
}
