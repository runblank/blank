//! How a chooser looks.

use blank_ui::Button;
use gpui::{ClickEvent, Context, Div, Render, Window, div, prelude::*, px};

use super::{ChooserEvent, TemplateChooser};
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
                .child(
                    div()
                        .flex_1()
                        .when(self.total == Some(0), |this| this.child("Nothing found.")),
                )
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
