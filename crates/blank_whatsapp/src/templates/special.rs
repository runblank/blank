//! The special kinds of template at Meta: cards, offers that end, bookings, products, orders to
//! pay, and login codes that an app takes by itself. Everything that is different for them
//! belongs here. Blank knows which kind a template is, but it can't submit one of these yet.

use serde_json::Value;

use crate::{Category, Template, TemplateKind, rules::template::kinds_of};

/// Whether a template of this kind has nothing but the ordinary parts.
pub(super) fn is_ordinary(kind: &TemplateKind) -> bool {
    matches!(kind, TemplateKind::Default | TemplateKind::CopyCode)
}

/// The parts of a special kind as Meta reads them.
pub(super) fn for_meta(_template: &Template) -> Option<Vec<Value>> {
    None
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
