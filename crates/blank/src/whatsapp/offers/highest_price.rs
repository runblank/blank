//! The most one delivery of an offer may cost.

use blank_protocol::{
    call,
    whatsapp::{Prices, PricesOf, TemplateFound, TemplateOf},
};
use blank_ui::{Button, SegmentedEvent};
use blank_whatsapp::HighestPrice as KeptPrice;
use gpui::{
    App, Context, Div, FocusHandle, IntoElement, Render, Subscription, Task, Window, div,
    prelude::*, px,
};

use super::price_fields::{PriceFields, metas_price};
use crate::whatsapp::{
    Frame, PlaceView, TemplateKey,
    parts::{Dialog, Mistakes, ask},
};

/// How many days Meta looks back.
const DAYS: u32 = 7;

/// The dialog with the highest price of one template.
pub struct HighestPrice {
    frame: Frame,
    focus: FocusHandle,
    template: Option<TemplateKey>,
    /// The price it had before.
    was: Option<KeptPrice>,
    /// What the fields wait for was read.
    is_read: bool,
    prices: Option<Prices>,
    fields: Option<PriceFields>,
    heard: Vec<Subscription>,
    reading: [Option<Task<()>>; 2],
}

impl HighestPrice {
    pub fn new(template: Option<TemplateKey>, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            frame,
            focus: cx.focus_handle(),
            is_read: template.is_none(),
            template,
            was: None,
            prices: None,
            fields: None,
            heard: Vec::new(),
            reading: [None, None],
        };
        let asked = this.template_of();
        let template = asked.and_then(|asked| {
            ask::<call::WhatsAppTemplate, _>(&this.frame, asked, cx, Self::take_template)
        });
        this.reading = [template, None];
        this.read_prices(cx);
        this
    }

    fn template_of(&self) -> Option<TemplateOf> {
        let TemplateKey { name, language } = self.template.clone()?;
        Some(TemplateOf { name, language })
    }

    fn take_template(&mut self, found: Option<TemplateFound>, cx: &mut Context<Self>) {
        let Some(found) = found else {
            return self.frame.close_dialog(cx);
        };
        self.was = found.template.highest_price;
        self.is_read = true;
        cx.notify();
    }

    fn read_prices(&mut self, cx: &mut Context<Self>) {
        let template = self.template_of();
        let asked = PricesOf {
            template,
            days: DAYS,
        };
        let take = |this: &mut Self, prices: Option<Prices>, cx: &mut Context<Self>| {
            this.prices = prices;
            cx.notify();
        };
        self.reading[1] = ask::<call::WhatsAppPrices, _>(&self.frame, asked, cx, take);
    }

    /// Makes the fields once everything they begin with was read.
    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prices) = self.prices.as_ref().filter(|_| self.is_read) else {
            return;
        };
        // An own price begins a tenth over Meta's.
        let first = (prices.meta.saturating_mul(11) + 9) / 10;
        self.fields = Some(PriceFields::new(
            self.was.as_ref(),
            first,
            &prices.currency,
            window,
            cx,
        ));
        self.hear(cx);
    }

    /// Hears what happens in every field there is now.
    fn hear(&mut self, cx: &mut Context<Self>) {
        let Some(fields) = &self.fields else {
            return;
        };
        let whose = cx.subscribe(&fields.whose, |_, _, _: &SegmentedEvent, cx| cx.notify());
        self.heard = vec![whose];
    }
}

impl PlaceView for HighestPrice {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl HighestPrice {
    /// Whose price counts, and the own ones.
    fn own(&self, prices: &Prices, fields: &PriceFields, cx: &mut Context<Self>) -> Div {
        let body = div().child(fields.whose.clone());
        if !fields.is_mine(cx) {
            return body.child(metas_price(prices, cx));
        }
        body.child(fields.mine(&Mistakes::default()))
    }
}

impl Render for HighestPrice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fields.is_none() {
            self.make(window, cx);
        }
        let mut left = div();
        if let (Some(prices), Some(fields)) = (&self.prices, &self.fields) {
            left = self.own(prices, fields, cx);
        }
        let left = left
            .id("price-own")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(16.0))
            .pt(px(16.0))
            .px(px(20.0))
            .pb(px(20.0))
            .overflow_y_scroll();
        let (by_cross, by_cancel) = (self.frame.clone(), self.frame.clone());
        let cancel = Button::new("price-cancel", "Cancel")
            .plain()
            .on_click(move |_, _, cx| by_cancel.close_dialog(cx));
        Dialog::new("Highest price", &self.focus, move |_, cx| {
            by_cross.close_dialog(cx);
        })
        .size(820.0, 520.0)
        .child(div().flex().flex_1().min_h_0().child(left))
        .footer(div().flex_1())
        .footer(cancel)
    }
}
