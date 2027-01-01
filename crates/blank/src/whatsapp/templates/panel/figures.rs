//! How an offer did: how many read it and tapped its button, and what it costs.

use blank_protocol::whatsapp::{TemplateFound, TemplateState};
use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, icons};
use blank_whatsapp::{ButtonKind, Category, Template, TemplateKind};
use gpui::{App, Div, FontWeight, SharedString, Stateful, div, prelude::*, px, svg};

use super::{TemplatePanel, actions::key_of};
use crate::whatsapp::{Place, parts::amount::price, templates::rows::percent};

impl TemplatePanel {
    /// The line with the figures. Only offers have one.
    pub(super) fn figures(&self, found: &TemplateFound, cx: &App) -> Option<Div> {
        let template = &found.template;
        let offer = template.category == Category::Marketing;
        if !(offer && found.state == TemplateState::Active && self.sends_offers) {
            return None;
        }
        let key = key_of(found);
        let results = || Place::TemplateResults {
            template: key.clone(),
        };
        let mut figures = Vec::new();
        if found.delivered > 0 {
            let read = percent(found.read, found.delivered);
            figures.push(self.figure("template-read", read, "Read", results(), cx));
            let taps = found.tapped as f64 * 100.0 / found.delivered as f64;
            let words = if has_link(template) {
                "Link taps"
            } else {
                "Button taps"
            };
            let taps = format!("{taps:.1}%");
            figures.push(self.figure("template-taps", taps, words, results(), cx));
        }
        if let Some((meta, currency)) = &self.meta_price {
            let (amount, words) = match &template.highest_price {
                Some(own) => (own.price, "Highest price"),
                None => (*meta, "Meta's price"),
            };
            let place = Place::HighestPrice {
                template: Some(key.clone()),
            };
            let amount = price(amount, currency);
            figures.push(self.figure("template-price", amount, words, place, cx));
        }
        if figures.is_empty() {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_none()
                .gap(px(28.0))
                .mt(px(12.0))
                .pt(px(14.0))
                .px(px(20.0))
                .pb(px(2.0))
                .border_t_1()
                .border_color(cx.theme().colors.line)
                .children(figures),
        )
    }

    /// A figure over what it is, which opens where more is told about it.
    fn figure(
        &self,
        id: &'static str,
        figure: String,
        words: &'static str,
        place: Place,
        cx: &App,
    ) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let frame = self.frame.clone();
        div()
            .id(id)
            .group(SharedString::from(id))
            .flex_none()
            .cursor_pointer()
            .on_click(move |_, _, cx| frame.open(place.clone(), cx))
            .child(
                div()
                    .text_size(px(16.0))
                    .line_height(px(22.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(figure),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .text_meta()
                    .line_height(px(20.0))
                    .text_color(colors.soft)
                    .group_hover(SharedString::from(id), move |style| {
                        style.text_color(colors.ink)
                    })
                    .child(words)
                    .child(
                        svg()
                            .data(icons::CHEVRON_RIGHT)
                            .flex_none()
                            .size(px(12.0))
                            .text_color(colors.soft)
                            .group_hover(SharedString::from(id), move |style| {
                                style.text_color(colors.ink)
                            }),
                    ),
            )
    }
}

/// Whether a tap on the template opens a website or something of the shop.
fn has_link(template: &Template) -> bool {
    let mut buttons = template.buttons.iter();
    buttons.any(|button| button.kind == ButtonKind::Website)
        || matches!(
            template.kind,
            TemplateKind::Catalog
                | TemplateKind::OneProduct
                | TemplateKind::SeveralProducts
                | TemplateKind::ProductCarousel(_)
                | TemplateKind::CheckoutButton { .. }
        )
}
