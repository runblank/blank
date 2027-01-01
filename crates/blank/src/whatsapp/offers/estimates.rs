//! What Meta expects at different highest prices: how many of a thousand get an offer, and what
//! each of them costs.

use std::rc::Rc;

use blank_protocol::whatsapp::{Estimate, Prices};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use blank_whatsapp::PRICE_COUNTRIES;
use gpui::{
    AnyElement, App, Div, FontWeight, IntoElement, SharedString, Stateful, Window, div, prelude::*,
    px, relative,
};

use crate::whatsapp::parts::amount::price;

/// How wide the prices and the costs are beside the bars.
const PRICE_WIDTH: f32 = 82.0;
const COST_WIDTH: f32 = 108.0;
const GAP: f32 = 14.0;

/// How far a row reaches over the sides of the words in it.
const OVER: f32 = 10.0;

/// Takes the price of a row.
pub type TakePrice = Rc<dyn Fn(i64, &mut Window, &mut App)>;

/// The name of a country as its own price has it, or else its code.
pub fn country_name(code: &str) -> &str {
    let known = PRICE_COUNTRIES.iter().find(|(_, known)| *known == code);
    known.map_or(code, |(name, _)| name)
}

/// All prices under each other, with the `chosen` one marked. A click takes another one.
pub fn estimates(prices: &Prices, chosen: Option<i64>, take: &TakePrice, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let head = three(
        "Highest price",
        div().child("Delivered out of 1,000"),
        "Cost of each",
    )
    .text_meta()
    .line_height(px(19.0))
    .text_color(colors.soft)
    .pb(px(5.5))
    .border_b_1()
    .border_color(colors.edge);
    let rows = prices.estimates.iter().enumerate().map(|(at, estimate)| {
        let is_chosen = chosen == Some(estimate.price);
        let (take, price) = (take.clone(), estimate.price);
        row(at, estimate, prices, is_chosen, cx)
            .on_click(move |_, window, cx| take(price, window, cx))
    });
    div().child(head).children(rows)
}

/// What stands beside each other in a row.
fn three(first: impl IntoElement, middle: Div, last: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(GAP))
        .child(div().flex_none().w(px(PRICE_WIDTH)).child(first))
        .child(middle.flex_1().min_w_0())
        .child(div().flex_none().w(px(COST_WIDTH)).text_right().child(last))
}

fn row(
    at: usize,
    estimate: &Estimate,
    prices: &Prices,
    is_chosen: bool,
    cx: &App,
) -> Stateful<Div> {
    let colors = cx.theme().colors;
    let write = |amount: i64| price(amount, &prices.currency);
    let is_metas = estimate.price == prices.meta;
    let small = || div().text_meta().text_color(colors.soft);
    let own = div()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(write(estimate.price)),
        )
        .when(is_metas, |this| {
            this.child(small().line_height(px(15.0)).child("Meta's price"))
        });
    let (least, most) = estimate.delivered;
    let bar = div().child(bar(least, most, is_chosen, cx)).child(
        small()
            .mt(px(4.0))
            .line_height(px(16.0))
            .child(format!("{least} to {most}")),
    );
    let cost = match estimate.cost {
        (least, most) if least == most => write(least),
        (least, most) => format!("{} to {}", write(least), write(most)),
    };
    let row = three(own, bar, SharedString::from(cost))
        .h(px(48.0))
        .mx(px(-OVER))
        .px(px(OVER))
        .border_b_1()
        .border_color(colors.line)
        .cursor_pointer();
    row.id(("estimate", at)).map(|row| match is_chosen {
        true => row.bg(colors.pick),
        false => row.hover(|style| style.bg(colors.hover)),
    })
}

/// How many of a thousand get it: at least as far as the full part, at most as far as the light
/// one.
fn bar(least: u32, most: u32, is_chosen: bool, cx: &App) -> AnyElement {
    let colors = cx.theme().colors;
    let share = |count: u32| relative(count.min(1_000) as f32 / 1_000.0);
    let part = || div().h_full().flex_none();
    div()
        .flex()
        .h(px(6.0))
        .w_full()
        .rounded(px(3.0))
        .overflow_hidden()
        .bg(if is_chosen { colors.field } else { colors.fill })
        // Parts are cut off straight, so the first one is round itself.
        .child(part().w(share(least)).rounded_l(px(3.0)).bg(colors.main))
        .child(
            part()
                .w(share(most.saturating_sub(least)))
                .rounded_r(px(3.0))
                .bg(colors.main.opacity(0.42)),
        )
        .into_any_element()
}
