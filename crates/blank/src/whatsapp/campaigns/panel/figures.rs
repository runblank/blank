//! How a campaign went: when it went out and to whom, and what came of it.

use blank_protocol::whatsapp::{Campaign, CampaignLine, OnWebsite};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use blank_whatsapp::{Category, Money, Template};
use gpui::{App, Div, FontWeight, div, prelude::*, px};

use super::{CampaignPanel, Shown};
use crate::whatsapp::parts::{
    When,
    amount::{count, money, price, rough_cost},
    tap_words,
};

impl CampaignPanel {
    /// The lines with the figures, under when it went out and to whom.
    pub(super) fn figures(&self, shown: &Shown, cx: &App) -> Vec<Div> {
        let Shown { campaign, template } = shown;
        let line = &campaign.line;
        let people = [
            ("Sent", line.sent),
            ("Delivered", line.delivered),
            ("Read", line.read),
            ("Replied", line.replied),
            ("Failed", line.failed),
        ];
        let people = people.map(|(words, number)| figure(count(number), words, cx));
        let mut lines = vec![
            div()
                .flex_none()
                .pt(px(12.0))
                .px(px(20.0))
                .text_color(cx.theme().colors.soft)
                .child(when_and_to_whom(line)),
            figure_line().justify_between().children(people),
        ];
        // Only offers cost something for each delivery, and only their taps are counted.
        let template = template.as_ref().map(|found| &found.template);
        let offer = template.filter(|template| template.category == Category::Marketing);
        if let Some(template) = offer.filter(|_| self.sends_offers && line.delivered > 0) {
            lines.push(taps(campaign, template, cx));
            lines.extend(campaign.website.as_ref().map(|site| on_website(site, cx)));
        }
        lines
    }
}

fn when_and_to_whom(line: &CampaignLine) -> String {
    let mut words = match line.at {
        Some(at) => format!("{}, from {}", When::at(at).date_and_time(), line.number),
        None => line.number.clone(),
    };
    if let Some(audience) = &line.audience {
        words += &format!(" to {audience}");
    }
    words
}

/// The taps on its buttons, and what it cost.
fn taps(campaign: &Campaign, template: &Template, cx: &App) -> Div {
    let tapped = campaign.tapped;
    let line = figure_line()
        .gap(px(28.0))
        .child(figure(count(tapped), tap_words(template), cx));
    let Some(Money { amount, currency }) = &campaign.cost else {
        return line;
    };
    let each = i64::try_from(tapped).ok().filter(|taps| *taps > 0);
    let each = each.map(|taps| price((amount + taps / 2) / taps, currency));
    line.child(figure(rough_cost(*amount, currency), "Cost", cx))
        .child(figure(each.unwrap_or_default(), "Each tap", cx))
}

/// What people did on the website after a tap.
fn on_website(website: &OnWebsite, cx: &App) -> Div {
    let sales = money(website.sales.amount, &website.sales.currency);
    figure_line()
        .pt(px(10.0))
        .gap(px(28.0))
        .child(figure(count(website.added_to_cart), "Added to cart", cx))
        .child(figure(count(website.purchases), "Purchases", cx))
        .child(figure(sales, "Website sales", cx))
}

pub(super) fn figure_line() -> Div {
    div()
        .flex()
        .flex_none()
        .pt(px(12.0))
        .px(px(20.0))
        .pb(px(2.0))
}

/// A figure over what it is.
pub(super) fn figure(figure: String, words: &'static str, cx: &App) -> Div {
    let label = div().text_meta().line_height(px(20.5));
    div()
        .flex_none()
        .child(
            div()
                .h(px(22.0))
                .text_size(px(16.0))
                .line_height(px(22.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(figure),
        )
        .child(label.text_color(cx.theme().colors.soft).child(words))
}
