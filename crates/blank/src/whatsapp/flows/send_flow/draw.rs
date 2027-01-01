//! How the window looks that sends a flow.

use blank_protocol::whatsapp::FlowLine;
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles};
use blank_whatsapp::Content;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, IntoElement, KeyDownEvent, Render,
    SharedString, Stateful, Window, div, prelude::*, px,
};

use super::{Fields, SendFlow};
use crate::whatsapp::{
    flows::rows::ONLY_IN_CHAT,
    links::rows::in_one_line,
    parts::{
        Dialog, FindKey, FormCell, Notice, amount::count, found, list_count, phone, pictures_of,
    },
    write::to_whom::ToWhom,
};

impl SendFlow {
    /// The search field, and at the right how many there are.
    fn bar(&self, cx: &App) -> Div {
        let shown = self.pages.read(cx).is_shown();
        let all = self.published.filter(|_| !shown).zip(self.total);
        let words = all.map(|(published, total)| match total == published {
            true => format!("{} published", count(published)),
            false => format!("{} of {}", count(total), count(published)),
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(42.0))
            .px(px(20.0))
            .pb(px(8.0))
            .children(self.fields.as_ref().map(|fields| fields.find.clone()))
            .children(words.map(|words| list_count(words, cx)))
    }

    fn list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let fields = self.fields.as_ref();
        let search = fields.map(|fields| fields.find.read(cx).words(cx).to_string());
        let search = search.unwrap_or_default();
        let rows = self.rows.iter().enumerate().map(|(at, line)| {
            let chosen = self.chosen.as_ref() == Some(&line.name);
            let name = line.name.clone();
            let row = flow_row(line, &search, cx)
                .id(at)
                .cursor_pointer()
                .when(chosen, |row| row.bg(colors.pick))
                .when(!chosen, |row| row.hover(move |row| row.bg(colors.hover)))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    window.focus(&this.list_focus, cx);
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
            .track_focus(&self.list_focus)
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let key = match event.keystroke.key.as_str() {
                    "up" => FindKey::Up,
                    "down" => FindKey::Down,
                    "enter" => FindKey::Enter,
                    _ => return,
                };
                cx.stop_propagation();
                this.key(key, cx);
            }))
            .children(lines)
    }

    /// The name of the chosen flow, what stands in the way, and the words it goes out with.
    fn middle(&self, cx: &App) -> Stateful<Div> {
        let fields = |fields: &Fields| {
            let cell = |label| FormCell::new(label).quiet().columns(1);
            [
                cell("Message").child(fields.text.clone()),
                cell("Button text").child(fields.label.clone()),
            ]
        };
        let refused = self.refused.iter().map(|refusal| {
            let notice = Notice::new(refusal.why.clone()).narrow();
            div().mb(px(2.0)).child(notice)
        });
        let refused: Vec<Div> = refused.collect();
        let open = self.open.as_ref();
        div()
            .id("flow-words")
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(14.0))
            .w(px(216.0))
            .px(px(18.0))
            .py(px(16.0))
            .border_l_1()
            .border_color(cx.theme().colors.line)
            .overflow_y_scroll()
            .children(open.map(|flow| {
                div()
                    .flex_none()
                    .line_height(px(20.0))
                    .font_weight(FontWeight(550.0))
                    .child(flow.name.clone())
            }))
            .children(refused)
            .children(open.and(self.fields.as_ref()).into_iter().flat_map(fields))
    }

    /// The flow as it will arrive. Its button plays it.
    fn phone(&self, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let business = self.to.as_ref().map(ToWhom::business_name);
        let phone = self.open.as_ref().map(|flow| {
            let message = Content::Flow {
                text: flow.text.clone(),
                label: flow.label.clone(),
                flow: flow.name.clone(),
            };
            // Another flow starts in the chat again.
            let id = format!("phone-of-{}", flow.name);
            phone(SharedString::from(id), business.unwrap_or_default())
                .pictures(pictures_of(flow, &self.pictures, cx))
                .flow(flow.clone())
                .says([message])
        });
        div()
            .flex_none()
            .w(px(292.0))
            .py(px(12.0))
            .border_l_1()
            .border_color(colors.line)
            .bg(colors.band)
            .overflow_hidden()
            .children(phone)
    }
}

/// The name of a flow with the list its answers go to, and its message in one line under them.
fn flow_row(line: &FlowLine, search: &str, cx: &App) -> Div {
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
                        .child(found(line.name.clone(), search, cx)),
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
        .child(div().truncate().text_color(colors.soft).child(found(
            in_one_line(&line.text),
            search,
            cx,
        )))
}

impl Render for SendFlow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fields.is_none() {
            self.make_fields(window, cx);
        }
        let colors = cx.theme().colors;
        let from = self.to.as_ref().map(|to| {
            let number = div().font_weight(FontWeight::SEMIBOLD);
            div()
                .flex()
                .gap(px(4.0))
                .text_color(colors.soft)
                .child("From")
                .child(number.child(to.chat.number.clone()))
        });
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
                .child(list.child(self.list(cx)).child(self.pages.clone()))
                .child(self.middle(cx))
                .child(self.phone(cx)),
        )
        .footer(div().flex_1().children(from))
        .footer(
            Button::new("flow-cancel", "Cancel")
                .plain()
                .on_click(move |_, _, cx| cancel.close_dialog(cx)),
        )
        .footer(
            Button::new("flow-send", "Send")
                .working(self.sending.is_some())
                .disabled(self.ready().is_none() && self.sending.is_none())
                .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
        )
    }
}
