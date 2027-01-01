//! The special kinds of template at Meta: cards, offers that end, bookings, products, orders to
//! pay, and login codes that an app takes by itself. Everything that is different for them
//! belongs here.

use serde_json::{Value, json};

use crate::{
    Booking, ButtonKind, Carousel, Category, CodeApps, LimitedOffer, ProductCarousel, Template,
    TemplateButton, TemplateKind,
    rules::template::{FEWEST_CARDS, HeaderKind, keeps, kinds_of},
};

use super::{TemplateIds, to_meta::button_for_meta};

/// How Meta marks a template that tells how far an order is. Nothing in its parts says so.
pub(super) const ORDER_STATUS: &str = "ORDER_STATUS";

/// Meta's words on the buttons that it doesn't let anybody change.
const SEE_CATALOG: &str = "View catalog";
const SEE_PRODUCT: &str = "View";
const SEE_PRODUCTS: &str = "View items";
const BUY: &str = "Buy now";
const PAY: &str = "Review and Pay";

/// The parts of a special kind as Meta reads them. Nothing when a sample file wasn't uploaded.
pub(super) fn for_meta(template: &Template, ids: &TemplateIds) -> Option<Vec<Value>> {
    let (kind, keeps) = (&template.kind, keeps(&template.kind, template.category));
    let mut parts = Vec::new();
    if *kind == TemplateKind::OneProduct {
        parts.push(product());
    } else if keeps.headers.contains(&HeaderKind::of(&template.header)) {
        parts.extend(template.header_for_meta(ids)?);
    }
    if let TemplateKind::LimitedOffer(offer) = kind {
        let given = json!({ "text": offer.offer.trim(), "has_expiration": offer.shows_end });
        parts.push(json!({ "type": "LIMITED_TIME_OFFER", "limited_time_offer": given }));
    }
    parts.push(template.body_for_meta());
    if keeps.footer {
        parts.extend(template.footer_for_meta());
    }
    let cards = match kind {
        TemplateKind::Carousel(carousel) => cards(carousel, ids)?,
        TemplateKind::ProductCarousel(carousel) => product_cards(carousel, ids),
        _ => Vec::new(),
    };
    if !cards.is_empty() {
        parts.push(json!({ "type": "CAROUSEL", "cards": cards }));
    }
    let buttons = buttons(kind, ids);
    if !buttons.is_empty() {
        parts.push(json!({ "type": "BUTTONS", "buttons": buttons }));
    }
    Some(parts)
}

/// What a product stands in, which is chosen each time the template is sent.
fn product() -> Value {
    json!({ "type": "HEADER", "format": "PRODUCT" })
}

fn buttons(kind: &TemplateKind, ids: &TemplateIds) -> Vec<Value> {
    let fixed = |kind: &str, text: &str| json!({ "type": kind, "text": text });
    match kind {
        TemplateKind::LimitedOffer(offer) => offer_buttons(offer, ids),
        TemplateKind::Booking(booking) => vec![details(booking)],
        TemplateKind::Catalog => vec![fixed("CATALOG", SEE_CATALOG)],
        TemplateKind::OneProduct => vec![fixed("SPM", SEE_PRODUCT)],
        TemplateKind::SeveralProducts => vec![fixed("MPM", SEE_PRODUCTS)],
        TemplateKind::OrderDetails => vec![fixed("ORDER_DETAILS", PAY)],
        TemplateKind::CheckoutButton { quick_replies } => {
            let replies = quick_replies.iter();
            let replies = replies.map(|reply| fixed("QUICK_REPLY", reply.trim()));
            [fixed("ORDER_DETAILS", BUY)]
                .into_iter()
                .chain(replies)
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The code of an offer, and then its website.
fn offer_buttons(offer: &LimitedOffer, ids: &TemplateIds) -> Vec<Value> {
    let mut code = TemplateButton::new(ButtonKind::CopyCode, "");
    code.value.clone_from(&offer.code);
    let website = TemplateButton {
        value: offer.address.clone(),
        dynamic: offer.dynamic,
        sample: offer.sample.clone(),
        ..TemplateButton::new(ButtonKind::Website, offer.label.trim())
    };
    let buttons = [code, website];
    let buttons = buttons.iter();
    buttons
        .filter_map(|button| button_for_meta(button, ids))
        .collect()
}

/// The button that opens the details of a booking. Its words are Meta's own.
fn details(booking: &Booking) -> Value {
    let mut button = json!({ "type": "BOOKING_STATUS" });
    for (key, address) in [
        ("booking_url", &booking.join),
        ("booking_management_url", &booking.change),
    ] {
        if !address.trim().is_empty() {
            button[key] = json!({ "url": address.trim() });
        }
    }
    if !booking.notes.trim().is_empty() {
        button["notes"] = json!({ "text": booking.notes.trim() });
    }
    button
}

/// The cards of a carousel, each with the same parts.
fn cards(carousel: &Carousel, ids: &TemplateIds) -> Option<Vec<Value>> {
    let format = if carousel.video { "VIDEO" } else { "IMAGE" };
    let cards = carousel.cards.iter().enumerate().map(|(place, card)| {
        let example = json!({ "header_handle": [ids.cards.get(place)?] });
        let mut parts = vec![json!({ "type": "HEADER", "format": format, "example": example })];
        if carousel.has_text {
            parts.push(json!({ "type": "BODY", "text": card.text.trim() }));
        }
        let buttons = carousel.buttons.iter().zip(&card.labels).zip(&card.values);
        let buttons = buttons.filter_map(|((kind, label), value)| {
            let mut button = TemplateButton::new((*kind)?, label.trim());
            button.value.clone_from(value);
            button_for_meta(&button, ids)
        });
        let buttons: Vec<Value> = buttons.collect();
        parts.push(json!({ "type": "BUTTONS", "buttons": buttons }));
        Some(json!({ "components": parts }))
    });
    cards.collect()
}

/// Cards with products. Meta reviews two of them, and then takes up to ten when it is sent.
fn product_cards(carousel: &ProductCarousel, ids: &TemplateIds) -> Vec<Value> {
    let button = match carousel.website {
        true => {
            // The address of each card ends with the code of its product.
            let website = TemplateButton {
                value: carousel.address.clone(),
                dynamic: carousel.dynamic,
                sample: format!("{}{SAMPLE_PRODUCT}", carousel.address.trim()),
                ..TemplateButton::new(ButtonKind::Website, carousel.label.trim())
            };
            button_for_meta(&website, ids)
        }
        false => Some(json!({ "type": "SPM", "text": SEE_PRODUCT })),
    };
    let buttons = json!({ "type": "BUTTONS", "buttons": [button] });
    let card = json!({ "components": [product(), buttons] });
    vec![card; FEWEST_CARDS]
}

/// A code of a product as it could be, for Meta's review.
const SAMPLE_PRODUCT: &str = "1001";

/// Adds to the button of a login code which apps take the code by themselves.
pub(super) fn fill_in(kind: &TemplateKind, button: &mut Value) {
    let (opens, code): (&str, &CodeApps) = match kind {
        TemplateKind::OneTap(code) => ("ONE_TAP", code),
        TemplateKind::ZeroTap(code) => ("ZERO_TAP", code),
        _ => return,
    };
    let apps = code.apps.iter().map(|app| {
        let (package, hash) = (app.package.trim(), app.hash.trim());
        json!({ "package_name": package, "signature_hash": hash })
    });
    button["otp_type"] = opens.into();
    button["autofill_text"] = code.label.trim().into();
    button["supported_apps"] = apps.collect();
    if matches!(kind, TemplateKind::ZeroTap(_)) {
        button["zero_tap_terms_accepted"] = code.accepted.into();
    }
}

/// Which special kind a template of Meta's list is, with its fields as a form starts them.
/// Nothing for an ordinary one.
pub(super) fn read(category: Category, said: &Value) -> Option<TemplateKind> {
    let parts = || said["components"].as_array().into_iter().flatten();
    let has = |kind: &str| parts().any(|part| part["type"] == kind);
    let buttons = || {
        parts()
            .filter_map(|part| part["buttons"].as_array())
            .flatten()
    };
    let button = |kind: &str| buttons().any(|button| button["type"] == kind);
    let with_products = || {
        let cards = parts()
            .filter_map(|part| part["cards"].as_array())
            .flatten();
        let heads = cards.filter_map(|card| card["components"].as_array());
        heads.flatten().any(|part| part["format"] == "PRODUCT")
    };
    let opens = |kind: &str| {
        buttons().any(|button| {
            button["otp_type"] == kind
                || button["url"]
                    .as_str()
                    .is_some_and(|url| url.contains(&format!("otp_type={kind}")))
        })
    };
    let name = if has("CAROUSEL") && with_products() {
        "Product carousel"
    } else if has("CAROUSEL") {
        "Carousel"
    } else if has("LIMITED_TIME_OFFER") {
        "Limited-time offer"
    } else if button("BOOKING_STATUS") {
        "Booking"
    } else if button("CATALOG") {
        "Catalog"
    } else if button("MPM") {
        "Several products"
    } else if button("SPM") {
        "One product"
    } else if button("ORDER_DETAILS") && category == Category::Marketing {
        "Checkout button"
    } else if button("ORDER_DETAILS") {
        "Order details"
    } else if said["sub_category"] == "ORDER_STATUS" {
        "Order status"
    } else if opens("ONE_TAP") {
        "One-tap autofill"
    } else if opens("ZERO_TAP") {
        "Zero-tap autofill"
    } else {
        return None;
    };
    // Meta may have moved it out of the category that has this kind.
    let all = [
        category,
        Category::Marketing,
        Category::Utility,
        Category::Authentication,
    ];
    let mut kinds = all.into_iter().flat_map(kinds_of);
    kinds.find(|kind| kind.name() == name)
}
