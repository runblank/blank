//! How somebody accepts Meta's terms for offers, before anything can be set.

use blank_protocol::{Nothing, call};
use blank_theme::ActiveTheme;
use blank_ui::Button;
use gpui::{Context, Div, div, prelude::*, px};

use super::OffersView;
use crate::whatsapp::{
    parts::{Notice, form_section, numbered_steps},
    persons_step::MANAGER_PAGE,
};

const WHY: &str = "From October 13, 2027, Meta will send offers only for businesses that have \
                   accepted its new terms. You accept them once for all your numbers.";

const STEPS: [&str; 3] = [
    "Open WhatsApp Manager and go to Overview.",
    "In Alerts, next to Marketing Messages API for WhatsApp, press Accept terms.",
    "Follow the steps to the end. Someone with full control of your business at Meta has to do \
     this.",
];

impl OffersView {
    /// Says what to do at Meta, with the way there.
    pub(super) fn terms(&self, cx: &mut Context<Self>) -> Div {
        let open = Button::new("offers-manager", "Open WhatsApp Manager").plain();
        let open = open.on_click(|_, _, cx| cx.open_url(MANAGER_PAGE));
        let again = Button::new("offers-check", "Check again").quiet();
        let again = again
            .working(self.asking.is_some())
            .on_click(cx.listener(|this, _, _, cx| {
                this.ask_meta::<call::WhatsAppOffersLook>(Nothing {}, cx);
            }));
        let whole = || div().col_span(4);
        let steps = numbered_steps(&STEPS, cx).line_height(px(20.0));
        let steps = steps.text_color(cx.theme().colors.soft);
        form_section(true, cx)
            .child(whole().child(Notice::new(WHY)))
            .child(whole().child(steps))
            .child(whole().flex().gap(px(8.0)).child(open).child(again))
    }
}
