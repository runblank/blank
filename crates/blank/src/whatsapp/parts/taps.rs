//! What the taps on a template are called.

use blank_whatsapp::{ButtonKind, Template, TemplateKind};

/// The words under the number of taps.
pub fn tap_words(template: &Template) -> &'static str {
    if has_link(template) {
        "Link taps"
    } else {
        "Button taps"
    }
}

/// Whether a tap on the template opens a website or something of the shop.
pub fn has_link(template: &Template) -> bool {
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
