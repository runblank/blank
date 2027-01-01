//! How the window looks that sends a flow.

use blank_protocol::whatsapp::FlowLine;
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, IntoElement, Render, Stateful, Window, div,
    prelude::*, px,
};

use super::SendFlow;
use crate::whatsapp::{flows::rows::ONLY_IN_CHAT, links::rows::in_one_line, parts::Dialog};

impl SendFlow {
    fn list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let rows = self.rows.iter();
        let rows = rows.map(|line| flow_row(line, cx).into_any_element());
        let mut lines: Vec<AnyElement> = rows.collect();
        if self.total == Some(0) {
            let words = div().p(px(26.0)).line_height(px(20.0));
            let words = words.text_color(colors.soft);
            lines.push(words.child("Nothing found.").into_any_element());
        }
        div()
            .id("flows-to-send")
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(lines)
    }
}

/// The name of a flow with the list its answers go to, and its message in one line under them.
fn flow_row(line: &FlowLine, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let list = line.answers_go_to.as_deref().unwrap_or(ONLY_IN_CHAT);
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(1.0))
        .py(px(8.0))
        .pl(px(20.0))
        .pr(px(14.0))
        .border_b_1()
        .border_color(colors.line)
        .text_body()
        .line_height(px(20.0))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight(550.0))
                        .child(line.name.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_meta()
                        .line_height(px(20.0))
                        .text_color(colors.soft)
                        .child(list.to_string()),
                ),
        )
        .child(
            div()
                .truncate()
                .text_color(colors.soft)
                .child(in_one_line(&line.text)),
        )
}

impl Render for SendFlow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        let list = div().flex().flex_col().flex_1().min_w_0();
        Dialog::new("Send a flow", &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(list.child(self.list(cx)).child(self.pages.clone())),
        )
    }
}
