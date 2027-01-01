//! The special kinds of template, and the fields that only they have.

use blank_whatsapp::{
    Category, TemplateKind,
    rules::template::{keeps, settle},
};
use gpui::{Context, Div, Window, prelude::*};

use super::{TemplateForm, kind_words::OF_KIND};
use crate::whatsapp::parts::{FormCell, FormText};

impl TemplateForm {
    /// The sections that only this kind has.
    pub(super) fn special(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Div> {
        match &self.template.kind {
            TemplateKind::Carousel(_) => self.carousel(window, cx),
            TemplateKind::LimitedOffer(_) => self.limited_offer(window, cx),
            TemplateKind::Booking(_) => vec![self.booking(window, cx)],
            TemplateKind::OneTap(_) | TemplateKind::ZeroTap(_) => {
                self.apps(window, cx).into_iter().collect()
            }
            TemplateKind::ProductCarousel(_) => {
                self.product_carousel(window, cx).into_iter().collect()
            }
            TemplateKind::CheckoutButton { .. } => {
                self.checkout_button(window, cx).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    /// Makes the template another kind, which has other parts.
    pub(super) fn set_kind(&mut self, kind: TemplateKind, cx: &mut Context<Self>) {
        self.template.kind = kind;
        self.card = 0;
        self.forget_kind();
        // A login code has Meta's own words. The others stay in the form for the way back.
        if self.template.category != Category::Authentication {
            if !keeps(&self.template.kind, self.template.category).buttons {
                self.template.buttons.clear();
                self.buttons_changed(cx);
            }
            settle(&mut self.template);
            self.stop_uploads(cx);
        }
        self.changed(cx);
    }

    /// Lets go of the fields of the kind it was before.
    pub(super) fn forget_kind(&mut self) {
        self.mistakes.forget(OF_KIND);
        self.forget_fields(OF_KIND);
    }

    /// A cell with a field of one line that only this kind has.
    pub(super) fn kind_line(
        &mut self,
        label: &'static str,
        at: &str,
        max: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let field = self.line(
            at,
            |window, cx| FormText::counted(max, window, cx),
            window,
            cx,
        );
        self.cell(label, at, cx).child(field)
    }
}
