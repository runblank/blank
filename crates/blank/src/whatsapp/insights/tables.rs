//! The tables under the chart of Insights.

use blank_protocol::whatsapp::{Charged, FreeReplies, Insights};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{AnyElement, App, Div, FontWeight, IntoElement, div, prelude::*, px};

use super::figure::Figure;
use crate::{
    cloud_time::month_name,
    whatsapp::{
        InsightsPart,
        parts::{
            FigureTable,
            amount::{cost, count, each_cost},
            share_bar,
        },
    },
};

/// How wide the name of a number and the count are beside the bar of its free replies.
const NAME: f32 = 70.0;
const USED: f32 = 96.0;

/// The tables of a part, side by side under a line.
pub(super) fn tables(part: InsightsPart, insights: &Insights, cx: &App) -> Div {
    let (left, right) = match part {
        InsightsPart::Messages => (by_number(insights), Some(by_kind(insights))),
        InsightsPart::Cost => (by_price(insights), free_replies(&insights.free, cx)),
        InsightsPart::Calls => (by_way(insights), None),
    };
    // The first one is 1.35 times as wide as the other.
    let side = |share: f32| div().flex_grow(share).flex_basis(px(0.0)).min_w_0();
    div()
        .flex()
        .flex_none()
        .gap(px(40.0))
        .pt(px(14.0))
        .border_t_1()
        .border_color(cx.theme().colors.line)
        .child(side(1.35).child(left))
        .child(side(1.0).children(right))
}

/// What each number sent and received.
fn by_number(insights: &Insights) -> FigureTable {
    let figures = Figure::of_part(InsightsPart::Messages);
    let heads = figures.iter().map(|figure| figure.words());
    let table = FigureTable::new(std::iter::once("Number").chain(heads));
    insights.numbers.iter().fold(table, |table, (name, of)| {
        let counts = figures
            .iter()
            .map(|figure| count(figure.of(of, 1.0) as u64));
        table.row(std::iter::once(name.clone()).chain(counts))
    })
}

fn by_kind(insights: &Insights) -> AnyElement {
    let total = &insights.total;
    FigureTable::new(["Kind", "Sent"])
        .row(["Templates".to_string(), count(total.templates)])
        .row(["Replies".to_string(), count(total.sent_replies)])
        .into_any_element()
}

/// How many messages of each kind were free and how many charged, and for how much.
fn by_price(insights: &Insights) -> FigureTable {
    let (total, currency) = (&insights.total, &insights.currency);
    let kinds = [
        ("Marketing", total.marketing),
        ("Utility", total.utility),
        ("Authentication", total.authentication),
        ("Replies", total.replies),
    ];
    let table = FigureTable::new(["Kind", "Free", "Charged", "Each", "Cost"]);
    kinds.into_iter().fold(table, |table, (name, of)| {
        let Charged {
            free,
            charged,
            cost: all,
        } = of;
        let (each, all) = match charged {
            _ if insights.others_pay => Default::default(),
            0 => (String::new(), cost(all, currency)),
            // A few messages can cost less than the smallest coin together.
            _ if all == 0 => (each_cost(0, 1, currency), each_cost(0, 1, currency)),
            charged => (each_cost(all, charged, currency), cost(all, currency)),
        };
        table.row([name.to_string(), count(free), count(charged), each, all])
    })
}

/// The calls of customers, which are free, and those to them.
fn by_way(insights: &Insights) -> FigureTable {
    let total = &insights.total;
    let minutes = |seconds: u64| count((seconds + 30) / 60);
    let charged = match insights.others_pay {
        true => String::new(),
        false => cost(total.calls_cost, &insights.currency),
    };
    FigureTable::new(["Calls", "Number", "Minutes", "Cost"])
        .row([
            "Incoming".to_string(),
            count(total.calls_in),
            minutes(total.seconds_in),
            "Free".to_string(),
        ])
        .row([
            "Outgoing".to_string(),
            count(total.calls_out),
            minutes(total.seconds_out),
            charged,
        ])
}

/// How many of the free replies of this month each number has used.
fn free_replies(free: &FreeReplies, cx: &App) -> Option<AnyElement> {
    let (year, month) = free.month.split_once('-')?;
    let month = month_name(month.parse().ok()?);
    let rows = free.used.iter().map(|(name, used)| {
        let words = format!("{} of {}", count(*used), count(free.of));
        let share = *used as f32 / free.of.max(1) as f32;
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .h(px(28.0))
            .child(div().flex_none().w(px(NAME)).truncate().child(name.clone()))
            .child(share_bar(share, cx))
            .child(
                div()
                    .flex_none()
                    .w(px(USED))
                    .text_right()
                    .font_weight(FontWeight::MEDIUM)
                    .child(words),
            )
    });
    let rows: Vec<Div> = rows.collect();
    let label = div()
        .mt(px(5.0))
        .mb(px(7.0))
        .text_meta()
        .text_color(cx.theme().colors.soft);
    let words = format!("Free replies in {month} {year}");
    let all = div().text_body().child(label.child(words)).children(rows);
    Some(all.into_any_element())
}
