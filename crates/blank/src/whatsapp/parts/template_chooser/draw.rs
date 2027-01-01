//! How a chooser looks.

use blank_theme::ActiveTheme;
use blank_ui::Button;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Render, Stateful, Window, div, prelude::*, px,
};

use super::{ChooserEvent, TemplateChooser, row::template_row};
use crate::whatsapp::parts::Dialog;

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

    fn list(&self, cx: &App) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let search = self.find.read(cx).words(cx);
        let mut lines: Vec<AnyElement> = Vec::new();
        for line in &self.rows {
            let row = template_row(line, search, cx);
            lines.push(row.into_any_element());
        }
        if self.total == Some(0) {
            let words = div().p(px(26.0)).text_color(colors.soft);
            lines.push(words.child("Nothing found.").into_any_element());
        }
        div()
            .id("templates")
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(lines)
    }
}

impl Render for TemplateChooser {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chooser = cx.entity();
        let close = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ChooserEvent::Closed));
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
    }
}
