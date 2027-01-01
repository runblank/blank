//! The screens of a flow: the row to go through them, and the title and the button of the one
//! that is open.

use blank_theme::ActiveTheme;
use blank_ui::{
    TextStyles, icons,
    sizes::{CORNER_CONTROL, CORNER_SMALL},
};
use blank_whatsapp::rules::flow::{LONGEST_BUTTON, LONGEST_TITLE};
use gpui::{
    ClickEvent, Context, Div, ElementId, Entity, Stateful, Window, div, prelude::*, px, svg,
};

use super::{FlowForm, GOES_ON, SENDS, new_screen, words::of_screen};
use crate::whatsapp::parts::{FormCell, FormText, Menu, MenuChoice, MenuLine, form_section};

/// How high a screen is in the row, how wide at most, and the room at its sides.
const HEIGHT: f32 = 32.0;
const WIDEST: f32 = 220.0;
const PAD_LEFT: f32 = 9.0;
const PAD_RIGHT: f32 = 11.0;

fn chip(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(7.0))
        .h(px(HEIGHT))
        .max_w(px(WIDEST))
        .pl(px(PAD_LEFT))
        .pr(px(PAD_RIGHT))
        .rounded(px(CORNER_CONTROL))
        .border_1()
        .text_button()
        .cursor_pointer()
}

impl FlowForm {
    /// The screens, and everything that stands on the open one.
    pub(super) fn screens(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (title, button) = ("title", "button");
        let mut words = |this: &mut Self, label, field, most, cx: &mut Context<Self>| {
            let at = of_screen(this.screen, field);
            let line = this.line(
                &at,
                |window, cx| FormText::counted(most, window, cx),
                window,
                cx,
            );
            this.cell(label, &at).child(line)
        };
        let title = words(self, "Screen title", title, LONGEST_TITLE, cx);
        let button = words(self, "Button", button, LONGEST_BUTTON, cx);
        let content = self.cell("", &of_screen(self.screen, "parts"));
        form_section(false, cx)
            .child(FormCell::new("").columns(4).child(self.strip(window, cx)))
            .child(title)
            .child(button)
            .child(content.columns(4).child(self.parts(window, cx)))
    }

    /// The screens in a row.
    fn strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let change = |this: &mut Self, key: &str, _: &mut Window, cx: &mut Context<Self>| {
            this.change_screens(key, cx);
        };
        let menu = self.menu("screens", HEIGHT, change, window, cx);
        let count = self.flow.screens.len();
        let chips: Vec<Div> = (0..count)
            .map(|place| self.screen_chip(place, &menu, cx))
            .collect();
        let colors = cx.theme().colors;
        let plus = svg().data(icons::PLUS).size(px(13.0));
        let add = chip("add-screen")
            .border_color(gpui::transparent_black())
            .text_color(colors.soft)
            .hover(move |style| style.bg(colors.btn_over))
            .on_click(cx.listener(|this, _, _, cx| this.add_screen(cx)))
            .child(plus.text_color(colors.soft))
            .child("Add screen");
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .children(chips)
            .child(add)
    }

    /// One screen by its number and its title. The open one leads to what can be done with it.
    fn screen_chip(&self, place: usize, menu: &Entity<Menu>, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let is_open = place == self.screen;
        let bad = self.mistakes.is_bad_in(&of_screen(place, ""));
        let (fill, line) = match is_open {
            true => (colors.pick, colors.pick_line),
            false => (colors.btn, colors.edge),
        };
        let title = self.flow.screens.get(place).map(|screen| &screen.title);
        let title = title.filter(|title| !title.is_empty());
        let title = title.map_or("Untitled", String::as_str).to_string();
        let number = div().flex_none().font_weight(gpui::FontWeight::NORMAL);
        let number = number.text_color(colors.soft);
        let more = (is_open && self.flow.screens.len() > 1).then(|| {
            div()
                .id(("screen-more", place))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(20.0))
                .mr(px(-5.0))
                .rounded(px(CORNER_SMALL))
                .hover(move |style| style.bg(colors.fill))
                .on_click(cx.listener(|this, click, window, cx| {
                    cx.stop_propagation();
                    this.offer_changes(click, window, cx);
                }))
                .child(
                    svg()
                        .data(icons::CHEVRON_DOWN)
                        .size(px(13.0))
                        .text_color(colors.soft),
                )
        });
        let screen = chip(("screen", place))
            .border_color(if bad { colors.bad } else { line })
            .bg(fill)
            .text_color(colors.ink)
            .when(!is_open, |this| {
                this.hover(move |style| style.bg(colors.btn_over))
                    .on_click(cx.listener(move |this, _, _, cx| this.show_screen(place, cx)))
            })
            .child(number.child((place + 1).to_string()))
            .child(div().min_w_0().truncate().child(title))
            .children(more);
        div()
            .relative()
            .child(screen)
            .when(is_open, |this| this.child(menu.clone()))
    }

    fn offer_changes(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((menu, _)) = self.menus.get("screens") else {
            return;
        };
        let last = self.screen + 1 == self.flow.screens.len();
        let lines = vec![
            MenuChoice::new("left", "Move left")
                .disabled(self.screen == 0)
                .into(),
            MenuChoice::new("right", "Move right").disabled(last).into(),
            MenuLine::Separator,
            MenuChoice::new("delete", "Delete screen")
                .dangerous()
                .into(),
        ];
        menu.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
    }

    /// Moves the open screen, or takes it away.
    fn change_screens(&mut self, key: &str, cx: &mut Context<Self>) {
        let (now, count) = (self.screen, self.flow.screens.len());
        let to = match key {
            "left" => now.checked_sub(1),
            "right" => Some(now + 1).filter(|next| *next < count),
            _ => None,
        };
        match to {
            Some(to) => self.flow.screens.swap(now, to),
            None if key == "delete" && count > 1 && now < count => {
                self.flow.screens.remove(now);
            }
            None => return,
        }
        self.mistakes.forget("screens.");
        self.forget_parts();
        self.show_screen(to.unwrap_or(now.saturating_sub(1)), cx);
        self.changed(cx);
    }

    /// Adds a screen after the others, which has the button that sends the answers then.
    fn add_screen(&mut self, cx: &mut Context<Self>) {
        if let Some(last) = self.flow.screens.last_mut()
            && last.button == SENDS
        {
            last.button = GOES_ON.to_string();
        }
        self.flow.screens.push(new_screen(SENDS));
        let place = self.flow.screens.len() - 1;
        self.show_screen(place, cx);
        self.changed(cx);
        self.go_to(of_screen(place, "title"), cx);
    }
}
