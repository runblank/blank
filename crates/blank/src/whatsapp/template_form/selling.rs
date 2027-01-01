//! The fields of the templates that sell: the button of every product to slide through.

use blank_whatsapp::{
    ProductCarousel, TemplateKind,
    rules::{address::LONGEST_ADDRESS, template::LONGEST_CARD_BUTTON},
};
use gpui::{Context, Div, Window, prelude::*};

use super::TemplateForm;
use crate::whatsapp::parts::{FormCell, form_section};

/// The buttons a card with a product can have, and how the address behind one is written.
const BUTTONS: [&str; 2] = ["View", "Visit website"];
const ADDRESSES: [&str; 2] = ["Static", "Dynamic"];

impl TemplateForm {
    /// The section with the button of every product to slide through.
    pub(super) fn product_carousel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let TemplateKind::ProductCarousel(cards) = &self.template.kind else {
            return None;
        };
        let (website, dynamic) = (cards.website, cards.dynamic);
        let button = self.choice(
            "kind.website",
            BUTTONS,
            BUTTONS[usize::from(website)],
            |this, name, cx| this.change_products(|cards| cards.website = name == BUTTONS[1], cx),
            window,
            cx,
        );
        let section = form_section(false, cx);
        let section = section.child(FormCell::new("Button of every card").child(button));
        if !website {
            return Some(section);
        }
        let text = self.kind_line("Button text", "kind.label", LONGEST_CARD_BUTTON, window, cx);
        let written = self.choice(
            "kind.dynamic",
            ADDRESSES,
            ADDRESSES[usize::from(dynamic)],
            |this, name, cx| this.change_products(|cards| cards.dynamic = name == ADDRESSES[1], cx),
            window,
            cx,
        );
        let address = self.kind_line("Website URL", "kind.address", LONGEST_ADDRESS, window, cx);
        Some(
            section
                .child(text)
                .child(FormCell::new("URL type").child(written))
                .child(address.columns(4)),
        )
    }

    fn change_products(
        &mut self,
        change: impl FnOnce(&mut ProductCarousel),
        cx: &mut Context<Self>,
    ) {
        if let TemplateKind::ProductCarousel(cards) = &mut self.template.kind {
            change(cards);
            self.changed(cx);
        }
    }
}
