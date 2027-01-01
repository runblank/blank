//! The question whether the business may call, as it stands under the words of a message.

use blank_protocol::whatsapp::MayCall;
use blank_theme::ActiveTheme;
use blank_ui::icons;
use blank_whatsapp::{ButtonKind, CallAnswer, Content};
use gpui::{App, Div, FontWeight, div, prelude::*, px, svg};

use super::ChatItem;
use crate::whatsapp::parts::When;

/// Whether a message asks it.
pub fn asks_to_call(content: &Content) -> bool {
    match content {
        Content::CallPermission { .. } => true,
        Content::Template(sent) => {
            let mut buttons = sent.buttons.iter();
            buttons.any(|button| button.kind == ButtonKind::CallPermission)
        }
        _ => false,
    }
}

/// Puts the answer to the last template that asked beside it. Meta says only whether the
/// person can be called, and not which template they answered.
pub fn answer_template(items: &mut [ChatItem], calls: MayCall) {
    let mut messages = items.iter_mut().rev().filter_map(|item| match item {
        ChatItem::Message(message) => Some(message),
        ChatItem::Call(_) => None,
    });
    let last = messages.find(|message| asks_to_call(&message.content));
    if let Some(last) = last
        && matches!(last.content, Content::Template(_))
    {
        last.call_answer = match calls {
            MayCall::Asked { .. } => Some(CallAnswer::Waiting),
            MayCall::Until { until } => Some(CallAnswer::Until { at: until }),
            MayCall::Always => Some(CallAnswer::Always),
            MayCall::No => None,
        };
    }
}

/// The question, and how it was answered. `under` says that words stand above it.
pub fn permission(business: &str, answer: Option<CallAnswer>, under: bool, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let answer = answer.map(|answer| match answer {
        CallAnswer::Waiting => "Waiting for an answer".to_string(),
        CallAnswer::Until { at } => format!("Allowed until {}", When::at(at).full_date()),
        // As the customer chose it on their phone.
        CallAnswer::Always => "Allow calls".to_string(),
        CallAnswer::No => "Not at this time".to_string(),
    });
    let phone = svg().data(icons::PHONE).size(px(15.0));
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .when(under, |this| {
            this.mt(px(9.0))
                .pt(px(9.0))
                .border_t_1()
                .border_color(colors.edge)
        })
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(32.0))
                .rounded_full()
                .bg(colors.bg)
                .child(phone.text_color(colors.soft)),
        )
        .child(
            div()
                .min_w_0()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("Can {business} call you?")),
                )
                .children(answer.map(|answer| div().text_color(colors.soft).child(answer))),
        )
}
