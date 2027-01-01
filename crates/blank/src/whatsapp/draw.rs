//! How the frame of WhatsApp looks.

use blank_theme::ActiveTheme;
use gpui::{Context, IntoElement, Render, Window, div, prelude::*};

use super::WhatsAppView;

impl Render for WhatsAppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let root = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .bg(colors.bg)
            .track_focus(&self.focus_handle);
        let Some(open) = &self.tab else {
            return root;
        };
        root.child(
            div().flex().flex_1().min_h_0().child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(open.view.view()),
            ),
        )
    }
}
