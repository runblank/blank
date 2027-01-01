//! What is left of the money that was added at Meta.

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, sizes::CORNER_CONTROL};
use blank_whatsapp::Money;
use gpui::{App, Div, FontWeight, div, prelude::*, px};

use crate::whatsapp::{
    Frame,
    parts::{Help, Trouble, amount::cost},
};

/// What is left, or that it is used up or soon will be. Nothing when the business pays another
/// way, or when Meta doesn't say how much there is.
pub(super) fn left(balance: Option<&Money>, frame: &Frame, cx: &App) -> Option<Div> {
    let standing = frame.store().and_then(|store| store.read(cx).whatsapp());
    if let Some(trouble) = standing.and_then(Trouble::of_money) {
        let notice = trouble.notice(frame);
        return Some(div().flex_none().mb(px(12.0)).child(notice));
    }
    let balance = balance?;
    let colors = cx.theme().colors;
    let frame = frame.clone();
    let add = Button::new("add-money", "Add money").plain();
    let add = add.on_click(move |_, _, cx| Help::AddMoney.open(&frame, cx));
    let left = div().font_weight(FontWeight::SEMIBOLD);
    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .h(px(38.0))
            .mb(px(10.0))
            .pl(px(12.0))
            .pr(px(6.0))
            .rounded(px(CORNER_CONTROL))
            .border_1()
            .border_color(colors.line)
            .text_body()
            .child(div().text_color(colors.soft).child("Balance at Meta"))
            .child(left.child(cost(balance.amount, &balance.currency)))
            .child(div().ml_auto().child(add)),
    )
}
