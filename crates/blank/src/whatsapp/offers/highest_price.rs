//! The most one delivery of an offer may cost.

use blank_protocol::{
    call,
    whatsapp::{Prices, PricesOf, TemplateFound, TemplateOf, TemplateState},
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, SegmentedEvent, TextStyles};
use blank_whatsapp::{
    HighestPrice as KeptPrice, Refusal, SetOffers, rules::offers::check_prices, stops,
};
use gpui::{
    App, Context, Div, FocusHandle, IntoElement, Render, Subscription, Task, Window, div,
    prelude::*, px,
};

use super::price_fields::{PRICE, PriceFields, kept, metas_price};
use crate::whatsapp::{
    Frame, PlaceView, TemplateKey,
    links::form::{Form, Progress},
    parts::{Dialog, ask},
};

/// How many days Meta looks back.
const DAYS: u32 = 7;

/// The dialog with the highest price of one template.
pub struct HighestPrice {
    frame: Frame,
    focus: FocusHandle,
    template: Option<TemplateKey>,
    /// The price it had before, and whether Meta sends the template.
    was: Option<KeptPrice>,
    is_active: bool,
    /// What the fields wait for was read.
    is_read: bool,
    prices: Option<Prices>,
    fields: Option<PriceFields>,
    heard: Vec<Subscription>,
    progress: Progress,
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
            is_active: false,
            prices: None,
            fields: None,
            heard: Vec::new(),
            progress: Progress::default(),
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
        self.is_active = found.state == TemplateState::Active;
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
        let whose = cx.subscribe(&fields.whose, |this, _, _: &SegmentedEvent, cx| {
            this.check(cx);
        });
        let own = cx.subscribe(&fields.amount, |this, amount, event, cx| {
            let filled = !amount.read(cx).text(cx).is_empty();
            this.touched(PRICE, filled, *event, cx);
        });
        self.heard = vec![whose, own];
        self.check(cx);
    }

    /// The price as the fields have it. `None` is Meta's.
    fn price(&self, cx: &App) -> Option<KeptPrice> {
        let own = self.fields.as_ref()?.filled(cx)?;
        kept(own, &self.prices.as_ref()?.currency)
    }

    /// Whether something is missing or wrong in the fields.
    fn is_unfinished(&self, cx: &App) -> bool {
        let fields = self.fields.as_ref();
        fields.is_none_or(|fields| fields.lacks_amount(cx)) || stops(&self.wrong(cx))
    }

    fn keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_unfinished(cx) {
            self.save(window, cx);
        }
    }
}

impl Form for HighestPrice {
    type Saves = SetOffers;

    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn progress(&mut self) -> &mut Progress {
        &mut self.progress
    }

    fn made(&self) -> &Progress {
        &self.progress
    }

    fn wrong(&self, cx: &App) -> Vec<Refusal> {
        let currency = self.prices.as_ref().map(|prices| prices.currency.as_str());
        check_prices(&self.filled(cx), currency.unwrap_or_default())
    }

    fn field(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        self.fields.as_ref()?.focus(name, cx)
    }

    fn mark(&self, cx: &mut Context<Self>) {
        if let Some(fields) = &self.fields {
            fields.mark(&self.progress.mistakes, cx);
        }
    }

    fn filled(&self, cx: &App) -> SetOffers {
        let own = self.fields.as_ref().and_then(|fields| fields.filled(cx));
        SetOffers {
            template: self.template.as_ref().map(|key| key.name.clone()),
            highest_price: Some(own.unwrap_or_default()),
            ..SetOffers::default()
        }
    }

    fn changes(&self, cx: &App) -> Option<SetOffers> {
        (self.price(cx) != self.was).then(|| self.filled(cx))
    }

    fn saved(&mut self, cx: &mut Context<Self>) {
        self.frame.close_dialog(cx);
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
        body.child(fields.mine(&self.progress.mistakes))
    }

    /// What stands at the bottom: what was refused, or how long a new price takes.
    fn says(&self, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let says = div().flex_1().min_w_0();
        if let Some(refused) = self.progress.stands_alone(self, cx) {
            let says = says.text_strong().text_color(colors.bad);
            return says.child(refused.why.clone());
        }
        let is_new = self.fields.is_some() && self.price(cx) != self.was;
        let waits = self.is_active && is_new;
        says.text_color(colors.soft).when(waits, |says| {
            says.child("A new price can take up to an hour to start.")
        })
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
        let save = Button::new("price-save", "Save")
            .working(self.progress.is_saving())
            .disabled(self.is_unfinished(cx))
            .on_click(cx.listener(|this, _, window, cx| this.keep(window, cx)));
        Dialog::new("Highest price", &self.focus, move |_, cx| {
            by_cross.close_dialog(cx);
        })
        .size(820.0, 520.0)
        .child(div().flex().flex_1().min_h_0().child(left))
        .footer(self.says(cx))
        .footer(cancel)
        .footer(save)
    }
}
