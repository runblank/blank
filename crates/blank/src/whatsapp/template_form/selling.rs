//! The fields of the templates that sell: the button of every product to slide through, and
//! the quick replies under the button that buys a product.

use blank_whatsapp::{
    ProductCarousel, TemplateKind,
    rules::{
        address::LONGEST_ADDRESS,
        template::{LONGEST_CARD_BUTTON, MOST_QUICK_REPLIES},
    },
};
use gpui::{Context, Div, Window, div, prelude::*, px};

use super::TemplateForm;
use crate::whatsapp::{
    parts::{FormCell, FormText, form_section},
    write::rows::more_button,
};

/// What the rules call the quick replies, all of them together.
const REPLIES: &str = "kind.quick_replies";

/// The buttons a card with a product can have, and how the address behind one is written.
const BUTTONS: [&str; 2] = ["View", "Visit website"];
const ADDRESSES: [&str; 2] = ["Static", "Dynamic"];

/// What the rules call a mistake in the field `at`. They don't tell the quick replies apart.
pub fn name_of_mistake(at: &str) -> &str {
    match at.strip_prefix(REPLIES) {
        Some(_) => REPLIES,
        None => at,
    }
}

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

    /// The section with the quick replies under the button that buys a product.
    pub(super) fn checkout_button(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let TemplateKind::CheckoutButton { quick_replies } = &self.template.kind else {
            return None;
        };
        let count = quick_replies.len();
        let mut rows = div().flex().flex_col().gap(px(6.0));
        for place in 0..count {
            let field = self.line(
                &format!("{REPLIES}.{place}"),
                |window, cx| {
                    let mut field = FormText::counted(LONGEST_CARD_BUTTON, window, cx);
                    field.set_cross(true, cx);
                    field
                },
                window,
                cx,
            );
            rows = rows.child(field);
        }
        if count < MOST_QUICK_REPLIES {
            let add = more_button(REPLIES, "Add quick reply", false, cx);
            let add = add.on_click(cx.listener(move |this, _, window, cx| {
                this.change_replies(|replies| replies.push(String::new()), cx);
                this.go_to(
                    format!("{REPLIES}.{count}"),
                    Self::scroll_to_row,
                    window,
                    cx,
                );
            }));
            rows = rows.child(div().flex().ml(px(-8.0)).child(add));
        }
        let cell = self.cell("Quick replies", REPLIES, cx);
        Some(form_section(false, cx).child(cell.columns(4).optional().child(rows)))
    }

    /// Takes away the quick reply in the field `at`.
    pub(super) fn remove_reply(&mut self, at: &str, cx: &mut Context<Self>) {
        let place = at.strip_prefix(REPLIES).and_then(|at| at.strip_prefix('.'));
        let Some(place) = place.and_then(|place| place.parse::<usize>().ok()) else {
            return;
        };
        let take_out = |replies: &mut Vec<String>| {
            if place < replies.len() {
                replies.remove(place);
            }
        };
        self.change_replies(take_out, cx);
    }

    /// Changes the quick replies. A field belongs to a place, and another reply may stand
    /// there now.
    fn change_replies(&mut self, change: impl FnOnce(&mut Vec<String>), cx: &mut Context<Self>) {
        if let TemplateKind::CheckoutButton { quick_replies } = &mut self.template.kind {
            change(quick_replies);
            self.forget_fields(REPLIES);
            self.changed(cx);
        }
    }
}
