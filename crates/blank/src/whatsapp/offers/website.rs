//! Counting what people do on the website after they tapped in an offer.

use blank_protocol::{
    call,
    whatsapp::{CountWebsite, Offers},
};
use blank_ui::{Button, sizes::CONTROL_HEIGHT};
use gpui::{Context, Div, IntoElement, MouseDownEvent, div, prelude::*, px};

use super::{OffersView, row};
use crate::whatsapp::parts::{numbered_steps, popup_frame, popup_under};

/// How wide the box under the button is.
const WIDTH: f32 = 252.0;

/// What has to be there before Meta hears of the website.
const STEPS: [&str; 3] = [
    "In Meta Events Manager, create a Meta Pixel and add it to your website.",
    "The pixel has to belong to the same business as your WhatsApp account.",
    "Come back here and press Check again.",
];

impl OffersView {
    /// The line of the website, with the button that connects it or lets go of it.
    pub(super) fn website(&self, offers: &Offers, cx: &mut Context<Self>) -> Div {
        let busy = self.asking.is_some();
        let (stands, button) = match &offers.website {
            Some(website) => {
                let button = Button::new("offers-website", "Disconnect").working(busy);
                let count = CountWebsite { on: false };
                let button = button.on_click(cx.listener(move |this, _, _, cx| {
                    this.ask_meta::<call::WhatsAppCountWebsite>(count, cx);
                }));
                (website.clone(), button)
            }
            None => {
                let button = Button::new("offers-website", "Connect");
                let button = button.on_click(cx.listener(|this, _, _, cx| {
                    this.connects = true;
                    cx.notify();
                }));
                ("Not connected".to_string(), button)
            }
        };
        let open = self.connects && offers.website.is_none();
        let popup = open.then(|| popup_under(CONTROL_HEIGHT, self.how_to_connect(cx)));
        let button = div().relative().child(button.plain()).children(popup);
        let button = button.into_any_element();
        row("Website results", Some(stands.into()), Some(button), cx)
    }

    /// The steps at Meta, with the button that looks whether they are done.
    fn how_to_connect(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = CountWebsite { on: true };
        let again = Button::new("offers-website-check", "Check again")
            .plain()
            .full()
            .working(self.asking.is_some())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ask_meta::<call::WhatsAppCountWebsite>(count, cx);
            }));
        popup_frame(cx)
            .w(px(WIDTH))
            .pt(px(8.0))
            .px(px(10.0))
            .pb(px(10.0))
            .child(
                numbered_steps(&STEPS, cx)
                    .gap(px(7.0))
                    .line_height(px(19.0)),
            )
            .child(div().mt(px(10.0)).child(again))
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.connects = false;
                cx.notify();
            }))
    }
}
