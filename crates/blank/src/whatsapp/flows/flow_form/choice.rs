//! The fields with a list of choices, and the menus of the form.

use gpui::{App, Context, Div, Entity, SharedString, Window, div, prelude::*};

use super::FlowForm;
use crate::whatsapp::{
    parts::{Menu, MenuEvent, MenuLine},
    template_form::choice_box::choice_box,
};

/// How high a field is.
const FIELD_HEIGHT: f32 = 30.0;

impl FlowForm {
    /// The field at `at`, which says `shown`. `lines` gives what it offers when it is opened,
    /// and `taken` hears the key of what was taken.
    pub(super) fn choice(
        &mut self,
        at: &str,
        shown: SharedString,
        lines: impl Fn(&Self, &App) -> Vec<MenuLine> + 'static,
        taken: impl Fn(&mut Self, &str, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let taken = move |this: &mut Self, key: &str, _: &mut Window, cx: &mut Context<Self>| {
            taken(this, key, cx);
        };
        let menu = self.menu(at, FIELD_HEIGHT, taken, window, cx);
        let (open, up) = (menu.clone(), menu.read(cx).is_open());
        let name = at.to_string();
        let field = choice_box(name.clone(), shown, self.mistakes.is_bad(at), up, cx);
        let field = field.on_click(cx.listener(move |this, click, window, cx| {
            let lines = lines(this, cx);
            let wide = this.place(&name).map(|place| place.size.width);
            open.update(cx, |menu, cx| {
                menu.set_min_width(wide.map_or(0.0, f32::from));
                menu.toggle(lines, click, window, cx);
            });
        }));
        div().relative().child(field).child(menu)
    }

    /// The menu at `at` under something `under` high. It is made when it is first drawn.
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
