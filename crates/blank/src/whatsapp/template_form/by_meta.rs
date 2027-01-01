//! What Meta may do with an offer: change it by itself, and take its own price.

use blank_whatsapp::OfferChanges;
use gpui::{AnyElement, Context, MouseDownEvent, div, prelude::*, px};

use super::{TemplateForm, choice_box::choice_box};
use crate::whatsapp::{
    Place,
    offers::highest_price::{HighestPrice, PriceChosen},
    parts::{FormCell, amount::price, popup_frame, popup_line, popup_under, pressed_at, tick_mark},
};

/// Finds one of the changes in what is allowed.
pub type Change = fn(&mut OfferChanges) -> &mut bool;

/// The changes Meta can make, by Meta's own names for them.
pub const CHANGES: [(&str, Change); 6] = [
    ("Image filtering", |changes| &mut changes.image_filtering),
    ("Headline extraction", |changes| {
        &mut changes.headline_extraction
    }),
    ("Tap-target title extraction", |changes| {
        &mut changes.tap_target_title
    }),
    ("Text formatting", |changes| &mut changes.text_formatting),
    ("Auto promotion tag", |changes| &mut changes.promotion_tag),
    ("Hyperlink formatting", |changes| {
        &mut changes.hyperlink_formatting
    }),
];

/// How many of the changes are allowed, in words.
fn allowed(mut changes: OfferChanges) -> String {
    let all = CHANGES.len();
    let on = CHANGES.iter().filter(|(_, find)| *find(&mut changes));
    match on.count() {
        0 => "None".to_string(),
        count if count == all => format!("All {all}"),
        count => format!("{count} of {all}"),
    }
}

impl TemplateForm {
    /// The fields an offer has once Meta's terms for offers are accepted.
    pub(super) fn by_meta(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let changes = FormCell::new("Automatic changes by Meta").child(self.changes_field(cx));
        let price = FormCell::new("Price per delivery").child(self.price_field(cx));
        vec![changes.into_any_element(), price.into_any_element()]
    }

    /// What Meta may change in this template: as chosen here, or else as for all offers.
    fn changes(&self) -> OfferChanges {
        let usual = self.beside.offers.as_ref().map(|offers| offers.changes);
        self.template.changes.or(usual).unwrap_or_default()
    }

    fn changes_field(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let changes = self.changes();
        let open = self.changes_open;
        let field = choice_box("offer-changes", allowed(changes), false, open, cx).on_click(
            cx.listener(|this, click, _, cx| {
                let press = this.changes_closed.take();
                let same = press.is_some_and(|press| pressed_at(click) == Some(press));
                this.changes_open = !this.changes_open && !same;
                cx.notify();
            }),
        );
        let popup = open.then(|| popup_under(30.0, self.changes_popup(changes, cx)));
        div().relative().child(field).children(popup)
    }

    fn changes_popup(
        &self,
        mut changes: OfferChanges,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let lines = CHANGES.map(|(name, find)| {
            let ticked = *find(&mut changes);
            popup_line(name, false, cx)
                .child(tick_mark(ticked, cx))
                .child(name)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let mut changes = this.changes();
                    let allowed = find(&mut changes);
                    *allowed = !*allowed;
                    this.template.changes = Some(changes);
                    this.changed(cx);
                }))
        });
        popup_frame(cx)
            .id("offer-changes-popup")
            .on_mouse_down_out(cx.listener(|this, press: &MouseDownEvent, _, cx| {
                this.changes_open = false;
                this.changes_closed = Some(press.position);
                cx.notify();
            }))
            .flex()
            .flex_col()
            .p(px(4.0))
            .children(lines)
    }

    fn price_field(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        choice_box("offer-price", self.price_words(), false, false, cx)
            .on_click(cx.listener(|this, _, _, cx| this.open_price(cx)))
    }

    /// Opens the dialog with the highest price, which goes into the draft with everything else.
    fn open_price(&mut self, cx: &mut Context<Self>) {
        let (price, frame) = (self.template.highest_price.clone(), self.frame.for_dialog());
        let dialog = cx.new(|cx| HighestPrice::new(None, frame, cx).with_price(price));
        let chosen = |this: &mut Self, _, chosen: &PriceChosen, cx: &mut Context<Self>| {
            this.template.highest_price.clone_from(&chosen.0);
            this.changed(cx);
        };
        self.price_chosen = Some(cx.subscribe(&dialog, chosen));
        let place = Place::HighestPrice { template: None };
        self.frame.open_dialog(place, dialog, cx);
    }

    fn price_words(&self) -> String {
        let meta = self.beside.meta_price.as_ref();
        match (&self.template.highest_price, meta) {
            (Some(highest), Some((_, currency))) => {
                format!("Up to {}", price(highest.price, currency))
            }
            (None, Some((meta, currency))) => format!("Meta's price, {}", price(*meta, currency)),
            (_, None) => "Meta's price".to_string(),
        }
    }
}
