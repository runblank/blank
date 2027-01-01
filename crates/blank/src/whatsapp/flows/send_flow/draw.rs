//! How the window looks that sends a flow.

use blank_protocol::whatsapp::FlowLine;
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, IntoElement, Render, Stateful, Window,
    div, prelude::*, px,
};

use super::SendFlow;
use crate::whatsapp::{
    flows::rows::ONLY_IN_CHAT,
    links::rows::in_one_line,
    parts::{Dialog, amount::count, list_count},
};

impl SendFlow {
    /// At the right, how many there are.
    fn bar(&self, cx: &App) -> Div {
        let shown = self.pages.read(cx).is_shown();
        let all = self.total.filter(|_| !shown);
        let words = all.map(|total| format!("{} published", count(total)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(42.0))
            .px(px(20.0))
            .pb(px(8.0))
            .children(words.map(|words| list_count(words, cx)))
    }

    fn list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let rows = self.rows.iter().enumerate().map(|(at, line)| {
            let chosen = self.chosen.as_ref() == Some(&line.name);
            let name = line.name.clone();
            let row = flow_row(line, cx)
                .id(at)
                .cursor_pointer()
                .when(chosen, |row| row.bg(colors.pick))
                .when(!chosen, |row| row.hover(move |row| row.bg(colors.hover)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.choose(name.clone(), cx);
                }));
            row.into_any_element()
        });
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
        let (frame, cancel) = (self.frame.clone(), self.frame.clone());
        let list = div().flex().flex_col().flex_1().min_w_0();
        Dialog::new("Send a flow", &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
        .bar(self.bar(cx))
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(list.child(self.list(cx)).child(self.pages.clone())),
        )
        .footer(div().flex_1())
        .footer(
            Button::new("flow-cancel", "Cancel")
                .plain()
                .on_click(move |_, _, cx| cancel.close_dialog(cx)),
        )
    }
}
