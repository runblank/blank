use blank_whatsapp::{ButtonKind, Category, Header, SentBooking, SentSpecial, SentTemplate};
use gpui::{AnyElement, App, Div, FontWeight, div, prelude::*};

use super::{
    Formatted,
    brush::Brush,
    bubble::{Bubble, button, words},
    cards::{button_icon, card, cards},
    colors,
    order::{order_sheet, order_status, payment},
    permission::{permission, permission_sheet},
    phone::icon,
    said::top,
    sheet::Sheet,
    shop::{
        catalog, catalog_sheet, one_product, product_cards, product_sheet, products, products_sheet,
    },
};
use crate::icons;

/// How many buttons stand under a message before the rest moves into a sheet.
const MOST_BUTTONS: usize = 3;

/// A template as it arrives.
pub(super) fn template(sent: &SentTemplate, brush: &Brush, cx: &mut App) -> Vec<AnyElement> {
    let bubble = Bubble::new(brush.zoom);
    let text = Formatted::new(&sent.body);
    match &sent.special {
        Some(SentSpecial::Carousel { cards: all }) => {
            let all = all.iter().map(|one| {
                let buttons = one.buttons.iter();
                let buttons = buttons.map(|button| (button.kind, button.text.clone()));
                card(brush, one.file.as_ref(), &one.text, buttons)
            });
            vec![bubble.text(&text).draw(), cards(brush, all.collect(), cx)]
        }
        Some(SentSpecial::LimitedOffer { offer, code, ends }) => {
            let days = ends.and_then(|ends| Some((brush.words?.days_until)(ends)));
            let bubble = top(bubble, &sent.header, brush)
                .part(limited(offer, code, days, brush))
                .text(&text);
            let bubble = if days.is_some_and(|days| days < 0) {
                bubble
            } else {
                bubble.button(button(Some(icons::COPY), "Copy code", brush.zoom))
            };
            let others = sent.buttons.iter();
            let bubble = others
                .filter(|other| other.kind != ButtonKind::CopyCode)
                .fold(bubble, |bubble, other| {
                    let icon = button_icon(other.kind);
                    bubble.button(button(Some(icon), &other.text, brush.zoom))
                });
            vec![bubble.draw()]
        }
        Some(SentSpecial::Booking(_)) => {
            let details = button(Some(icons::CALENDAR), "View details", brush.zoom);
            let bubble = top(bubble, &sent.header, brush)
                .text(&text)
                .footer(&sent.footer)
                .button(brush.opens(0, details));
            vec![bubble.draw()]
        }
        Some(SentSpecial::Catalog { product }) => {
            vec![catalog(product.as_ref(), &sent.body, &sent.footer, brush)]
        }
        Some(SentSpecial::Product { product }) => {
            vec![one_product(product, &sent.body, &sent.footer, brush)]
        }
        Some(SentSpecial::Products { sections }) => {
            let title = header_words(&sent.header);
            let (body, footer) = (&sent.body, &sent.footer);
            vec![products(title, sections, body, footer, "View items", brush)]
        }
        Some(SentSpecial::ProductCards { products, label }) => {
            product_cards(products, label.as_deref(), &sent.body, brush, cx)
        }
        // A marketing message sells right away, any other shows the order first.
        Some(SentSpecial::Payment(order)) if sent.category != Category::Marketing => {
            vec![payment(
                order,
                &sent.header,
                &sent.body,
                &sent.footer,
                brush,
            )]
        }
        Some(SentSpecial::Payment(_)) => {
            let buy = brush.opens(0, button(None, "Buy now", brush.zoom));
            let bubble = top(bubble, &sent.header, brush)
                .text(&text)
                .footer(&sent.footer)
                .button(buy);
            let bubble = sent.buttons.iter().fold(bubble, |bubble, one| {
                let icon = button_icon(one.kind);
                bubble.button(button(Some(icon), &one.text, brush.zoom))
            });
            vec![bubble.draw()]
        }
        Some(SentSpecial::OrderStatus(status)) => {
            vec![order_status(status, &sent.body, &sent.footer, brush)]
        }
        None => plain(sent, brush, cx),
    }
}

/// The words at the top of a template, when it has words there.
fn header_words(header: &Header) -> &str {
    match header {
        Header::Text { text } => text,
        _ => "",
    }
}

/// A template with nothing but its words and buttons.
fn plain(sent: &SentTemplate, brush: &Brush, cx: &mut App) -> Vec<AnyElement> {
    let zoom = brush.zoom;
    let bubble = Bubble::new(zoom);
    let bubble = if sent.header == Header::None {
        bubble
    } else {
        bubble.wide()
    };
    let bubble = top(bubble, &sent.header, brush)
        .text(&Formatted::new(&sent.body))
        .footer(&sent.footer);
    if asks_to_call(sent) {
        return vec![bubble.draw(), permission(brush, cx)];
    }
    let more = sent.buttons.len() > MOST_BUTTONS;
    let shown = if more { MOST_BUTTONS - 1 } else { MOST_BUTTONS };
    let bubble = sent.buttons.iter().take(shown).fold(bubble, |bubble, one| {
        if one.kind == ButtonKind::Flow {
            return bubble.button(brush.flow_button(&one.text));
        }
        // A code that fills itself in has nothing to copy.
        let fills_itself = sent.category == Category::Authentication && one.value.is_empty();
        let icon = (!fills_itself).then(|| button_icon(one.kind));
        bubble.button(button(icon, &one.text, zoom))
    });
    let bubble = if more {
        let all = button(Some(icons::LIST), "See all options", zoom);
        bubble.button(brush.opens(0, all))
    } else {
        bubble
    };
    vec![bubble.draw()]
}

fn asks_to_call(sent: &SentTemplate) -> bool {
    let mut buttons = sent.buttons.iter();
    buttons.any(|button| button.kind == ButtonKind::CallPermission)
}

/// The sheet that opens from a button of a template.
pub(super) fn template_sheet(
    sent: &SentTemplate,
    card: usize,
    brush: &Brush,
) -> Option<AnyElement> {
    Some(match &sent.special {
        Some(SentSpecial::Booking(booking)) => booking_sheet(booking, &sent.header, brush),
        Some(SentSpecial::Catalog { .. }) => catalog_sheet(brush),
        Some(SentSpecial::Product { product }) => product_sheet(product, brush),
        Some(SentSpecial::Products { sections }) => {
            products_sheet(header_words(&sent.header), sections, brush)
        }
        Some(SentSpecial::ProductCards { products, .. }) => {
            product_sheet(products.get(card)?, brush)
        }
        Some(SentSpecial::Payment(order)) => order_sheet(order, brush),
        None if asks_to_call(sent) => permission_sheet(brush),
        None => sent
            .buttons
            .iter()
            .fold(
                Sheet::new("All options", brush).only_shows(),
                |sheet, one| {
                    let words = if one.text.is_empty() {
                        "Button"
                    } else {
                        &one.text
                    };
                    sheet.line(Some(button_icon(one.kind)), words)
                },
            )
            .draw(),
        _ => return None,
    })
}

/// An offer with its code, and how many days are left of it.
fn limited(offer: &str, code: &str, days: Option<i64>, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let left = days.map(|days| match days {
        ..0 => "Offer ended".to_owned(),
        0 => "Ends today".to_owned(),
        1 => "Ends in 1 day".to_owned(),
        days => format!("Ends in {days} days"),
    });
    let small = || {
        div()
            .text_size(zoom.px(12.0))
            .line_height(zoom.px(16.0))
            .text_color(colors::soft())
    };
    div()
        .flex()
        .items_center()
        .gap(zoom.px(9.0))
        .mt(zoom.px(6.0))
        .mb(zoom.px(4.0))
        .py(zoom.px(8.0))
        .px(zoom.px(9.0))
        .rounded(zoom.px(7.0))
        .bg(colors::box_fill())
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(zoom.px(30.0))
                .rounded_full()
                .bg(colors::green())
                .child(icon(icons::TAG, 15.0, colors::paper(), zoom)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(zoom.px(13.0))
                        .line_height(zoom.px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if offer.is_empty() { "Offer" } else { offer }.to_owned()),
                )
                .children(left.map(|left| {
                    small()
                        .when(days.is_some_and(|days| days <= 0), |line| {
                            line.text_color(colors::late())
                        })
                        .child(left)
                }))
                .child(small().child(format!("Code: {code}"))),
        )
}

/// What stands behind View details: when, where, and how to reach the business.
fn booking_sheet(booking: &SentBooking, header: &Header, brush: &Brush) -> AnyElement {
    let zoom = brush.zoom;
    let when = brush.words.map_or(String::new(), |words| {
        let from = format!(
            "{}, {}",
            (words.date)(booking.starts),
            (words.time)(booking.starts)
        );
        match booking.ends {
            Some(ends) => format!("{from} to {}", (words.time)(ends)),
            None => from,
        }
    });
    let change = if booking.change.is_empty() {
        ""
    } else {
        "Change or cancel"
    };
    let rows = [
        (icons::CALENDAR, when.as_str()),
        (icons::MAP_PIN, &booking.place),
        (icons::PHONE, &booking.phone),
        (icons::MAIL, &booking.email),
        (icons::EXTERNAL_LINK, &booking.join),
        (icons::CLOCK, change),
    ];
    let sheet = rows
        .into_iter()
        .filter(|(_, words)| !words.is_empty())
        .fold(
            Sheet::new(header_words(header).to_owned(), brush),
            |sheet, (drawing, words)| sheet.line(Some(drawing), words),
        );
    let sheet = if booking.notes.is_empty() {
        sheet
    } else {
        sheet.part(
            div()
                .flex_none()
                .mt(zoom.px(6.0))
                .mx(zoom.px(16.0))
                .pt(zoom.px(9.0))
                .border_t(zoom.px(1.0))
                .border_color(colors::row_line())
                .text_size(zoom.px(13.0))
                .line_height(zoom.px(18.0))
                .child(words(&Formatted::new(&booking.notes), zoom)),
        )
    };
    sheet.draw()
}
