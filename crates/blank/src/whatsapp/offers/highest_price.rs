//! The most one delivery of an offer may cost, with what Meta expects at each price.

use std::rc::Rc;

use blank_protocol::{
    Nothing, call,
    whatsapp::{
        Agreement, Offers, Prices, PricesOf, TemplateFound, TemplateOf, TemplateState, WhatsAppNews,
    },
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, PickChoice, PickList, PickListEvent, SegmentedEvent, TextStyles};
use blank_whatsapp::{
    HighestPrice as KeptPrice, Refusal, SetOffers, rules::offers::check_prices, stops,
};
use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, IntoElement, Render, SharedString,
    Subscription, Task, Window, div, prelude::*, px,
};

use super::{
    agreement::{PriceAgreement, Signed},
    estimates::{TakePrice, country_name, estimates},
    price_fields::{PRICE, PriceFields, kept, metas_price},
};
use crate::whatsapp::{
    Frame, PlaceView, TemplateKey,
    links::form::{Form, Progress},
    parts::{Dialog, ask},
};

/// The numbers of days Meta can look back for its estimate.
const DAYS: [(u32, &str); 4] = [
    (1, "Last day"),
    (7, "Last 7 days"),
    (14, "Last 14 days"),
    (28, "Last 28 days"),
];
const FIRST_DAYS: u32 = 7;

/// How wide the estimate is beside the fields.
const ESTIMATE_WIDTH: f32 = 452.0;

/// The price somebody chose for a template that has no name yet. `None` is Meta's.
pub struct PriceChosen(pub Option<KeptPrice>);

/// The dialog with the highest price of one template.
pub struct HighestPrice {
    frame: Frame,
    focus: FocusHandle,
    /// The template the price is saved for. Without one, who opened the dialog hears of it.
    template: Option<TemplateKey>,
    /// The price it had before, and whether Meta sends the template.
    was: Option<KeptPrice>,
    is_active: bool,
    /// What the fields wait for was read.
    is_read: bool,
    /// The agreement, until somebody has signed it.
    agreement: Option<(Entity<PriceAgreement>, Subscription)>,
    is_signed: bool,
    prices: Option<Prices>,
    /// From how many days Meta's estimate is.
    days: Option<(Entity<PickList>, Subscription)>,
    fields: Option<PriceFields>,
    heard: Vec<Subscription>,
    progress: Progress,
    reading: [Option<Task<()>>; 3],
}

impl EventEmitter<PriceChosen> for HighestPrice {}

impl HighestPrice {
    pub fn new(template: Option<TemplateKey>, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            frame,
            focus: cx.focus_handle(),
            is_read: template.is_none(),
            template,
            was: None,
            is_active: false,
            agreement: None,
            is_signed: false,
            prices: None,
            days: None,
            fields: None,
            heard: Vec::new(),
            progress: Progress::default(),
            reading: [None, None, None],
        };
        let offers = ask::<call::WhatsAppOffers, _>(&this.frame, Nothing {}, cx, Self::take_offers);
        let asked = this.template_of();
        let template = asked.and_then(|asked| {
            ask::<call::WhatsAppTemplate, _>(&this.frame, asked, cx, Self::take_template)
        });
        this.reading = [offers, template, None];
        this.read_prices(FIRST_DAYS, cx);
        this
    }

    /// Begins with a price that is kept nowhere yet.
    pub fn with_price(mut self, price: Option<KeptPrice>) -> Self {
        self.was = price;
        self
    }

    fn template_of(&self) -> Option<TemplateOf> {
        let TemplateKey { name, language } = self.template.clone()?;
        Some(TemplateOf { name, language })
    }

    fn take_offers(&mut self, offers: Offers, cx: &mut Context<Self>) {
        self.is_signed = matches!(offers.agreement, Agreement::Signed { .. });
        if !self.is_signed {
            let frame = self.frame.clone();
            let agreement = cx.new(|cx| PriceAgreement::new(frame, cx).before_price());
            let signed = cx.subscribe(&agreement, |this, _, _: &Signed, cx| {
                this.agreement = None;
                this.is_signed = true;
                cx.notify();
            });
            self.agreement = Some((agreement, signed));
        }
        cx.notify();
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

    fn read_prices(&mut self, days: u32, cx: &mut Context<Self>) {
        let template = self.template_of();
        let asked = PricesOf { template, days };
        let take = |this: &mut Self, prices: Option<Prices>, cx: &mut Context<Self>| {
            this.prices = prices;
            cx.notify();
        };
        self.reading[2] = ask::<call::WhatsAppPrices, _>(&self.frame, asked, cx, take);
    }

    /// Makes the fields once everything they begin with was read.
    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prices) = self.prices.as_ref().filter(|_| self.is_read) else {
            return;
        };
        let place = (prices.country.as_str(), prices.currency.as_str());
        // An own price begins a tenth over Meta's.
        let first = (prices.meta.saturating_mul(11) + 9) / 10;
        self.fields = Some(PriceFields::new(
            self.was.as_ref(),
            first,
            place,
            window,
            cx,
        ));
        let days = cx.new(|cx| {
            let choices = DAYS.map(|(days, words)| PickChoice::new(days.to_string(), words));
            PickList::new(window, cx)
                .with_no_none()
                .with_choices(choices.to_vec())
                .with_chosen(FIRST_DAYS.to_string())
        });
        let picked = cx.subscribe(&days, |this, _, event: &PickListEvent, cx| {
            if let PickListEvent::Picked(Some(days)) = event {
                this.read_prices(days.parse().unwrap_or(FIRST_DAYS), cx);
            }
        });
        self.days = Some((days, picked));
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
        for one in &fields.countries {
            let country = one.country.clone();
            self.heard
                .push(cx.subscribe(&one.amount, move |this, amount, event, cx| {
                    let filled = !amount.read(cx).text(cx).is_empty();
                    let name = PriceFields::name_of(&country, cx);
                    this.touched(&name, filled, *event, cx);
                }));
            let picked = |this: &mut Self, _, event: &PickListEvent, cx: &mut Context<Self>| {
                if let (PickListEvent::Picked(_), Some(fields)) = (event, &this.fields) {
                    fields.offer_free(cx);
                    this.check(cx);
                }
            };
            self.heard.push(cx.subscribe(&one.country, picked));
        }
        self.check(cx);
    }

    /// The price as the fields have it. `None` is Meta's.
    fn price(&self, cx: &App) -> Option<KeptPrice> {
        let (own, countries) = self.fields.as_ref()?.filled(cx);
        kept(own?, &countries, &self.prices.as_ref()?.currency)
    }

    /// Whether something is missing or wrong in the fields.
    fn is_unfinished(&self, cx: &App) -> bool {
        let fields = self.fields.as_ref();
        fields.is_none_or(|fields| fields.lacks_amount(cx)) || stops(&self.wrong(cx))
    }

    fn keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_unfinished(cx) {
            return;
        }
        if self.template.is_none() {
            cx.emit(PriceChosen(self.price(cx)));
            return self.frame.close_dialog(cx);
        }
        self.save(window, cx);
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
        let filled = self.fields.as_ref().map(|fields| fields.filled(cx));
        let (own, other_countries) = filled.unwrap_or_default();
        SetOffers {
            template: self.template.as_ref().map(|key| key.name.clone()),
            highest_price: Some(own.unwrap_or_default()),
            other_countries,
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
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if let Some((agreement, _)) = &self.agreement {
            agreement.update(cx, |agreement, cx| agreement.heard(news, cx));
        }
    }

    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.progress.is_saving().then_some(&self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.progress.why()
    }

    fn has_words(&self) -> bool {
        true
    }
}

impl HighestPrice {
    /// Whose price counts, and the own ones.
    fn own(&self, prices: &Prices, fields: &PriceFields, cx: &mut Context<Self>) -> Div {
        let body = div().child(fields.whose.clone());
        if !fields.is_mine(cx) {
            return body.child(metas_price(prices, cx));
        }
        let add = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if let Some(fields) = &mut this.fields {
                fields.add_next(window, cx);
                this.hear(cx);
            }
        };
        let remove = |this: &mut Self, country: &Entity<PickList>, cx: &mut Context<Self>| {
            if let Some(fields) = &mut this.fields {
                fields.remove(country, cx);
                this.hear(cx);
            }
        };
        body.children(fields.mine(&self.progress.mistakes, add, remove, cx))
    }

    /// What Meta expects at each price.
    fn estimate(&self, prices: &Prices, fields: &PriceFields, cx: &mut Context<Self>) -> Div {
        let country = country_name(&prices.country);
        let days = self.days.as_ref().map(|(days, _)| days.clone());
        let head = div()
            .flex()
            .items_center()
            .mb(px(10.0))
            .child(
                div()
                    .flex_1()
                    .text_button()
                    .child(format!("Meta's estimate for {country}")),
            )
            .child(div().flex_none().w(px(132.0)).children(days));
        let chosen = match fields.is_mine(cx) {
            true => self.price(cx).map(|price| price.price),
            false => Some(prices.meta),
        };
        let this = cx.weak_entity();
        let metas = prices.meta;
        let take: TakePrice = Rc::new(move |price, _, cx| {
            this.update(cx, |this, cx| {
                if let Some(fields) = &this.fields {
                    fields.take((price != metas).then_some(price), cx);
                    this.check(cx);
                }
            })
            .ok();
        });
        div()
            .child(head)
            .child(estimates(prices, chosen, &take, cx))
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
        if let Some((agreement, _)) = &self.agreement {
            return agreement.clone().into_any_element();
        }
        if self.fields.is_none() {
            self.make(window, cx);
        }
        let colors = cx.theme().colors;
        let mut left = div();
        let mut right = div();
        if let (true, Some(prices), Some(fields)) = (self.is_signed, &self.prices, &self.fields) {
            left = self.own(prices, fields, cx);
            right = self.estimate(prices, fields, cx);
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
        let right = right
            .id("price-estimate")
            .flex_none()
            .w(px(ESTIMATE_WIDTH))
            .pt(px(14.0))
            .px(px(20.0))
            .pb(px(16.0))
            .border_l_1()
            .border_color(colors.line)
            .bg(colors.band)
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
        .child(div().flex().flex_1().min_h_0().child(left).child(right))
        .footer(self.says(cx))
        .footer(cancel)
        .footer(save)
        .into_any_element()
    }
}
