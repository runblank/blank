//! The fields of an offer that ends: what it gives, its code, and the website behind it.

use blank_ui::PickChoice;
use blank_whatsapp::{
    TemplateKind,
    rules::{
        address::LONGEST_ADDRESS,
        template::{LONGEST_BUTTON, LONGEST_OFFER, LONGEST_OFFER_CODE},
    },
};
use gpui::{Context, Div, Window, div, prelude::*};

use super::{TemplateForm, fields::Offer};
use crate::whatsapp::parts::{FormCell, form_section};

/// How the address of the website can be written.
const STATIC: &str = "Static";
const DYNAMIC: &str = "Dynamic";

impl TemplateForm {
    /// The sections of an offer that ends.
    pub(super) fn limited_offer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let TemplateKind::LimitedOffer(offer) = &self.template.kind else {
            return Vec::new();
        };
        let (shows_end, dynamic) = (offer.shows_end, offer.dynamic);
        let ends = self
            .tick("Show when the offer ends", shows_end, cx)
            .on_click(cx.listener(|this, _, _, cx| {
                if let TemplateKind::LimitedOffer(offer) = &mut this.template.kind {
                    offer.shows_end = !offer.shows_end;
                    this.changed(cx);
                }
            }));
        let offer = self.kind_line("Offer", "kind.offer", LONGEST_OFFER, window, cx);
        let code = "Sample offer code";
        let code = self.kind_line(code, "kind.code", LONGEST_OFFER_CODE, window, cx);
        let button = self.kind_line("Website button", "kind.label", LONGEST_BUTTON, window, cx);
        let chosen = if dynamic { DYNAMIC } else { STATIC };
        let choices = [STATIC, DYNAMIC].map(|name| PickChoice::new(name, name));
        let url_type = self.pick(
            "kind.dynamic",
            Offer::new(choices, chosen),
            |this, key, cx| {
                if let TemplateKind::LimitedOffer(offer) = &mut this.template.kind {
                    offer.dynamic = key == DYNAMIC;
                    this.changed(cx);
                }
            },
            window,
            cx,
        );
        let url = "Website URL";
        let url = self.kind_line(url, "kind.address", LONGEST_ADDRESS, window, cx);
        let sample = dynamic
            .then(|| self.kind_line("Sample URL", "kind.sample", LONGEST_ADDRESS, window, cx));
        let about = form_section(false, cx)
            .child(offer)
            .child(code)
            .child(div().col_span(4).flex().child(ends));
        let website = form_section(false, cx)
            .child(button)
            .child(FormCell::new("URL type").child(url_type))
            .child(url.columns(4))
            .children(sample.map(|sample| sample.columns(4)));
        vec![about, website]
    }
}
