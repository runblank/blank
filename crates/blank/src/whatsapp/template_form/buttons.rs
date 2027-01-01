//! The buttons under the message: quick replies together and calls to action together, as Meta
//! wants them.

use blank_theme::ActiveTheme;
use blank_ui::{Button, icons};
use blank_whatsapp::{
    ButtonKind, TemplateButton,
    rules::template::{MOST_BUTTONS, STOP_FOOTER},
};
use gpui::{
    AnyElement, Context, Div, Entity, FontWeight, IntoElement, Window, div, prelude::*, px,
};

use super::{
    TemplateForm,
    button_kinds::{button_called, kind_choices},
    words::of_button,
};
use crate::whatsapp::parts::{Menu, MenuEvent, MenuLine, form_section};

impl TemplateForm {
    /// The section with the buttons.
    pub(super) fn buttons_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let kinds: Vec<ButtonKind> = self.template.buttons.iter().map(|it| it.kind).collect();
        let both = kinds
            .iter()
            .any(|kind| kind.is_reply() != kinds[0].is_reply());
        let mut rows: Vec<AnyElement> = Vec::new();
        for (place, kind) in kinds.iter().enumerate() {
            let before = place.checked_sub(1).map(|before| kinds[before].is_reply());
            if before != Some(kind.is_reply()) {
                let first = place == 0;
                let words = if kind.is_reply() {
                    "Quick reply"
                } else {
                    "Call to action"
                };
                let head = div()
                    .flex()
                    .items_center()
                    .h(px(if first { 28.0 } else { 40.0 }))
                    .mb(px(6.0))
                    .gap(px(4.0))
                    .when(!first, |head| {
                        head.pt(px(12.0)).border_t_1().border_color(colors.line)
                    })
                    .child(div().font_weight(FontWeight::MEDIUM).child(words))
                    .when(first && both, |head| head.child(self.swap_button(cx)));
                rows.push(head.into_any_element());
            }
            rows.push(self.button_row(place, *kind, window, cx).into_any_element());
        }
        let list = self.cell("Buttons", "buttons", cx);
        let list = list.columns(4).optional_beside();
        let add = self.add_button(window, cx);
        form_section(false, cx).child(
            list.child(div().flex().flex_col().children(rows))
                .child(div().flex().child(add)),
        )
    }

    fn swap_button(&self, cx: &mut Context<Self>) -> Button {
        Button::new("move-buttons", "Move below")
            .icon_only(icons::ARROW_UP_DOWN)
            .quiet()
            .on_click(cx.listener(|this, _, _, cx| {
                let buttons = &mut this.template.buttons;
                if let Some(first) = buttons.first().map(|button| button.kind.is_reply()) {
                    buttons.sort_by_key(|button| button.kind.is_reply() == first);
                }
                this.buttons_changed(cx);
            }))
    }

    /// "Add button" with its menu.
    fn add_button(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let buttons = &self.template.buttons;
        let full = buttons.len() >= MOST_BUTTONS;
        let alone = buttons.iter().any(|button| button.kind.stands_alone());
        let menu = self.menu("buttons.new", 28.0, Self::take_new_button, window, cx);
        let toggle = menu.clone();
        let button = Button::new("add-button", "Add button")
            .plain()
            .icon(icons::PLUS)
            .disabled(full || alone)
            .on_click(cx.listener(move |this, click, window, cx| {
                let mut lines = vec![MenuLine::Heading("Quick reply buttons".into())];
                lines.extend(kind_choices(&this.template, None, true));
                lines.push(MenuLine::Separator);
                lines.push(MenuLine::Heading("Call-to-action buttons".into()));
                lines.extend(kind_choices(&this.template, None, false));
                toggle.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
            }));
        div().relative().child(button).child(menu)
    }

    fn take_new_button(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = button_called(name) else {
            return;
        };
        let new = self.new_button(kind, String::new());
        self.template.buttons.push(new);
        // Those of its group stand together, so it may not stay the last one.
        self.buttons_changed(cx);
        let mut buttons = self.template.buttons.iter();
        let place = buttons
            .rposition(|button| button.kind.is_reply() == kind.is_reply())
            .unwrap_or_default();
        let field = match kind {
            ButtonKind::CopyCode => "value",
            _ => "text",
        };
        let at = of_button(place, field);
        self.go_to(at, Self::scroll_to_row, window, cx);
    }

    /// A button of this kind, as the form starts it.
    pub(super) fn new_button(&self, kind: ButtonKind, text: String) -> TemplateButton {
        let text = kind.own_text().map_or(text, ToString::to_string);
        let mut button = TemplateButton::new(kind, text);
        if kind == ButtonKind::PhoneNumber {
            button.country.clone_from(&self.beside.country);
        }
        button
    }

    /// The buttons are other ones, or stand in another order.
    pub(super) fn buttons_changed(&mut self, cx: &mut Context<Self>) {
        let buttons = &mut self.template.buttons;
        if let Some(first) = buttons.first().map(|button| button.kind.is_reply()) {
            buttons.sort_by_key(|button| button.kind.is_reply() != first);
        }
        let stops = |button: &TemplateButton| button.kind == ButtonKind::StopPromotions;
        match (buttons.iter().any(stops), self.own_footer.take()) {
            (true, Some(own)) => self.own_footer = Some(own),
            (true, None) => {
                let own = std::mem::replace(&mut self.template.footer, STOP_FOOTER.to_string());
                self.own_footer = Some(own).filter(|own| own != STOP_FOOTER);
            }
            (false, Some(own)) => self.template.footer = own,
            (false, None) if self.template.footer == STOP_FOOTER => self.template.footer.clear(),
            (false, None) => {}
        }
        self.forget_fields("buttons.");
        self.changed(cx);
    }

    /// Lets go of the fields whose names begin with `start`. A field belongs to a place, and
    /// another button or another card may stand there now.
    pub(super) fn forget_fields(&mut self, start: &str) {
        self.fields.retain(|at, _| !at.starts_with(start));
        self.picks.retain(|at, _| !at.starts_with(start));
    }

    /// The open part of a menu. `taken` takes the key of what was chosen in it.
    pub(super) fn menu(
        &mut self,
        at: &str,
        under: f32,
        taken: impl Fn(&mut Self, &str, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Menu> {
        let (menu, _) = self.menus.entry(at.to_string()).or_insert_with(|| {
            let menu = cx.new(|cx| Menu::new(under, window, cx));
            let heard = cx.subscribe_in(&menu, window, move |this, _, event, window, cx| {
                let MenuEvent::Taken(key) = event;
                taken(this, key, window, cx);
            });
            (menu, heard)
        });
        menu.clone()
    }
}
