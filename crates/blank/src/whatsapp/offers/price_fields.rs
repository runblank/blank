//! The fields of a highest price: whose price counts, and the own one.

use blank_protocol::whatsapp::Prices;
use blank_theme::ActiveTheme;
use blank_ui::{PickChoice, Segmented};
use blank_whatsapp::{HighestPrice, Money};
use gpui::{App, Div, Entity, FocusHandle, Focusable, FontWeight, Window, div, prelude::*, px};

use super::estimates::country_name;
use crate::whatsapp::parts::{
    FormCell, FormText, Mistakes,
    amount::{price, sign},
};

/// The own price by the name its mistakes go by.
pub const PRICE: &str = "highest_price";

/// The two answers to whose price counts.
pub const METAS: &str = "meta";
pub const MINE: &str = "mine";

/// How many letters an amount can have.
const LONGEST: usize = 8;

/// An amount that can't be read stands for this one, which no check lets through.
const UNREADABLE: f64 = -1.0;

/// The fields of a highest price.
pub struct PriceFields {
    pub whose: Entity<Segmented>,
    pub amount: Entity<FormText>,
    currency: String,
}

impl PriceFields {
    /// The fields with the price a template has, or else with `first` in place of an own one.
    pub fn new(
        price: Option<&HighestPrice>,
        first: i64,
        currency: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let whose = cx.new(|cx| {
            let choices = [(METAS, "Meta's price"), (MINE, "My highest price")];
            let choices = choices.map(|(key, words)| PickChoice::new(key, words));
            Segmented::new(cx)
                .with_choices(choices.to_vec())
                .with_chosen(if price.is_some() { MINE } else { METAS })
                .like_field()
                .tall()
                .full()
        });
        let own = price.map_or(first, |price| price.price);
        Self {
            whose,
            amount: amount_field(&written(own, currency), currency, window, cx),
            currency: currency.to_string(),
        }
    }

    /// Whether the own price counts, and not Meta's.
    pub fn is_mine(&self, cx: &App) -> bool {
        self.whose.read(cx).chosen() == Some(MINE)
    }

    /// Takes a price that Meta has an estimate for.
    pub fn take(&self, price: Option<i64>, cx: &mut App) {
        let whose = if price.is_some() { MINE } else { METAS };
        self.whose
            .update(cx, |field, cx| field.set_chosen(Some(whose.into()), cx));
        if let Some(price) = price {
            let text = written(price, &self.currency);
            self.amount
                .update(cx, |amount, cx| amount.set_text(&text, cx));
        }
    }

    /// The own price. Nothing stands for Meta's.
    pub fn filled(&self, cx: &App) -> Option<f64> {
        let own = || read(self.amount.read(cx).text(cx), &self.currency);
        self.is_mine(cx).then(own)
    }

    /// Whether the amount is missing.
    pub fn lacks_amount(&self, cx: &App) -> bool {
        self.is_mine(cx) && self.amount.read(cx).text(cx).trim().is_empty()
    }

    /// What holds the keyboard in the field of this name.
    pub fn focus(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        (name == PRICE).then(|| self.amount.focus_handle(cx))
    }

    /// Marks the amount red when it has a mistake.
    pub fn mark(&self, mistakes: &Mistakes, cx: &mut App) {
        let bad = mistakes.is_bad(PRICE);
        self.amount.update(cx, |field, cx| field.set_bad(bad, cx));
    }

    /// The field of an own price.
    pub fn mine(&self, mistakes: &Mistakes) -> FormCell {
        FormCell::new("Per delivery")
            .close()
            .mistakes(mistakes.at(PRICE))
            .child(self.amount.clone())
    }
}

fn amount_field(text: &str, currency: &str, window: &mut Window, cx: &mut App) -> Entity<FormText> {
    cx.new(|cx| {
        let field = FormText::with_input(window, cx, |input| input.with_max_length(LONGEST));
        let mut field = field.starts_with(sign(currency));
        field.set_text(text, cx);
        field
    })
}

/// An amount as somebody types it, such as `0.95` for 95 paise.
fn written(smallest: i64, currency: &str) -> String {
    let unit = Money::of(1.0, currency).map_or(100, |unit| unit.amount.max(1));
    let decimals = unit.ilog10() as usize;
    format!("{:.decimals$}", smallest as f64 / unit as f64)
}

/// Reads what somebody typed, in the whole unit of the currency.
fn read(text: &str, currency: &str) -> f64 {
    let amount = Money::read(text, currency).filter(|read| read.amount > 0);
    let unit = Money::of(1.0, currency).map_or(100, |unit| unit.amount.max(1));
    amount.map_or(UNREADABLE, |read| read.amount as f64 / unit as f64)
}

/// A price as Blank keeps it.
pub fn kept(own: f64, currency: &str) -> Option<HighestPrice> {
    Some(HighestPrice {
        price: Money::of(own, currency)?.amount,
        ..HighestPrice::default()
    })
}

/// What stands under the choice while Meta's price counts.
pub fn metas_price(prices: &Prices, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let strong = div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.ink);
    let country = country_name(&prices.country);
    div()
        .flex()
        .gap(px(4.0))
        .text_color(colors.soft)
        .child(strong.child(price(prices.meta, &prices.currency)))
        .child(format!("per delivery in {country}"))
}
