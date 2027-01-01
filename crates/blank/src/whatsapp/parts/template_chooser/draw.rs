//! How a chooser looks.

use blank_theme::ActiveTheme;
use blank_ui::Button;
use gpui::{
    AnyElement, ClickEvent, Context, Div, KeyDownEvent, Render, Stateful, Window, div, prelude::*,
    px,
};

use super::{
    ChooserEvent, TemplateChooser,
    keys::{is, named},
    row::template_row,
};
use crate::whatsapp::parts::{Dialog, FindKey};

impl TemplateChooser {
    /// The search field and the filters.
    fn bar(&self) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(42.0))
            .pl(px(20.0))
            .pr(px(20.0))
            .pb(px(8.0))
            .child(self.find.clone())
            .child(self.filters.clone())
    }

    fn list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let search = self.find.read(cx).words(cx).to_string();
        let mut lines: Vec<AnyElement> = Vec::new();
        for line in &self.rows {
            let template = named(line);
            let chosen = self.chosen.as_ref().is_some_and(|chosen| is(line, chosen));
            let row = template_row(line, &search, cx)
                .id(lines.len())
                .cursor_pointer()
                .when(chosen, |row| row.bg(colors.pick))
                .when(!chosen, |row| row.hover(move |row| row.bg(colors.hover)))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    window.focus(&this.list_focus, cx);
                    this.choose(template.clone(), window, cx);
                }));
            lines.push(row.into_any_element());
        }
        if self.total == Some(0) {
            let words = div().p(px(26.0)).text_color(colors.soft);
            lines.push(words.child("Nothing found.").into_any_element());
        }
        div()
            .id("templates")
            .track_focus(&self.list_focus)
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = match event.keystroke.key.as_str() {
                    "up" => FindKey::Up,
                    "down" => FindKey::Down,
                    "enter" => FindKey::Enter,
                    _ => return,
                };
                cx.stop_propagation();
                this.key(key, window, cx);
            }))
            .children(lines)
    }
}

impl Render for TemplateChooser {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chooser = cx.entity();
        let close = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ChooserEvent::Closed));
        let take = cx.listener(|this, _: &ClickEvent, _, cx| this.take(cx));
        Dialog::new("Choose a template", &self.focus, move |_, cx| {
            chooser.update(cx, |_, cx| cx.emit(ChooserEvent::Closed));
        })
        .bar(self.bar())
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(self.list(cx))
                .child(self.pages.clone()),
        )
        .footer(div().flex_1())
        .footer(
            Button::new("chooser-cancel", "Cancel")
                .plain()
                .on_click(close),
        )
        .footer(
            Button::new("chooser-take", "Use template")
                .disabled(!self.is_ready())
                .on_click(take),
        )
    }
}
