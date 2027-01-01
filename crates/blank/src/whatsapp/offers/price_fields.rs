//! The fields of a highest price: whose price counts, the own one, and those of other countries.

use std::collections::BTreeMap;

use blank_protocol::whatsapp::Prices;
use blank_theme::ActiveTheme;
use blank_ui::{Button, PickChoice, PickList, PickListSize, Segmented, icons};
use blank_whatsapp::{HighestPrice, Money, PRICE_COUNTRIES};
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, Window, div,
    prelude::*, px,
};

use super::estimates::country_name;
use crate::whatsapp::parts::{
    FormCell, FormText, Mistakes,
    amount::{price, sign},
};

/// The own price by the name its mistakes go by, and the start of that of a country.
pub const PRICE: &str = "highest_price";
const COUNTRY: &str = "other_countries.";

/// The two answers to whose price counts.
pub const METAS: &str = "meta";
pub const MINE: &str = "mine";

/// How many letters an amount can have.
const LONGEST: usize = 8;

/// An amount that can't be read stands for this one, which no check lets through.
const UNREADABLE: f64 = -1.0;

/// The price of one other country.
pub struct CountryPrice {
    pub country: Entity<PickList>,
    pub amount: Entity<FormText>,
}

impl CountryPrice {
    fn name(&self, cx: &App) -> String {
        PriceFields::name_of(&self.country, cx)
    }
}

/// The fields of a highest price.
pub struct PriceFields {
    pub whose: Entity<Segmented>,
    pub amount: Entity<FormText>,
    pub countries: Vec<CountryPrice>,
    currency: String,
    /// The country of the business, which has the own price.
    home: String,
}

impl PriceFields {
    /// The fields with the price a template has, or else with `first` in place of an own one.
    pub fn new(
        price: Option<&HighestPrice>,
        first: i64,
        (home, currency): (&str, &str),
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
        let mut fields = Self {
            whose,
            amount: amount_field(&written(own, currency), currency, window, cx),
            countries: Vec::new(),
            currency: currency.to_string(),
            home: home.to_string(),
        };
        for (country, price) in price.iter().flat_map(|price| &price.countries) {
            fields.add(country, &written(*price, currency), window, cx);
        }
        fields
    }

    /// The name that the mistakes of a country's amount go by.
    pub fn name_of(country: &Entity<PickList>, cx: &App) -> String {
        let country = country.read(cx).chosen().unwrap_or_default();
        format!("{COUNTRY}{country}")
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

    fn add(&mut self, country: &str, amount: &str, window: &mut Window, cx: &mut App) {
        let chosen = country.to_string();
        let country = cx.new(|cx| {
            PickList::new(window, cx)
                .with_size(PickListSize::Tall)
                .with_no_none()
                .with_chosen(chosen)
        });
        let amount = amount_field(amount, &self.currency, window, cx);
        self.countries.push(CountryPrice { country, amount });
        self.offer_free(cx);
    }

    /// Adds the next country that has no price yet, at the own one.
    pub fn add_next(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(next) = self.free(cx).first() {
            let amount = self.amount.read(cx).text(cx).to_string();
            self.add(next, &amount, window, cx);
        }
    }

    pub fn remove(&mut self, country: &Entity<PickList>, cx: &mut App) {
        self.countries.retain(|one| one.country != *country);
        self.offer_free(cx);
    }

    /// The countries that have no price yet.
    fn free(&self, cx: &App) -> Vec<&'static str> {
        let taken = |name: &str| {
            let mut countries = self.countries.iter();
            countries.any(|one| one.country.read(cx).chosen() == Some(name))
        };
        let all = PRICE_COUNTRIES.iter();
        let others = all.filter(|(name, code)| *code != self.home && !taken(name));
        others.map(|(name, _)| *name).collect()
    }

    /// Lets every country be changed into one that has no price yet.
    pub fn offer_free(&self, cx: &mut App) {
        let free = self.free(cx);
        for one in &self.countries {
            one.country.update(cx, |country, cx| {
                let own = country.chosen().unwrap_or_default().to_string();
                let names = free.iter().map(|name| name.to_string());
                let names = [own].into_iter().chain(names);
                let choices = names.map(|name| PickChoice::new(name.clone(), name));
                country.set_choices(choices.collect(), cx);
            });
        }
    }

    /// The own price, and those of other countries. Nothing stands for Meta's price.
    pub fn filled(&self, cx: &App) -> (Option<f64>, BTreeMap<String, f64>) {
        if !self.is_mine(cx) {
            return (None, BTreeMap::new());
        }
        let countries = self.countries.iter().filter_map(|one| {
            let country = one.country.read(cx).chosen()?.to_string();
            Some((country, read(one.amount.read(cx).text(cx), &self.currency)))
        });
        let own = read(self.amount.read(cx).text(cx), &self.currency);
        (Some(own), countries.collect())
    }

    /// Whether an amount is missing.
    pub fn lacks_amount(&self, cx: &App) -> bool {
        let is_empty = |field: &Entity<FormText>| field.read(cx).text(cx).trim().is_empty();
        let mut others = self.countries.iter();
        self.is_mine(cx) && (is_empty(&self.amount) || others.any(|one| is_empty(&one.amount)))
    }

    /// What holds the keyboard in the field of this name.
    pub fn focus(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        if name == PRICE {
            return Some(self.amount.focus_handle(cx));
        }
        let mut countries = self.countries.iter();
        let found = countries.find(|one| one.name(cx) == name)?;
        Some(found.amount.focus_handle(cx))
    }

    /// Marks the amounts with a mistake red.
    pub fn mark(&self, mistakes: &Mistakes, cx: &mut App) {
        let own = (PRICE.to_string(), &self.amount);
        let others = self.countries.iter().map(|one| (one.name(cx), &one.amount));
        let all: Vec<(String, &Entity<FormText>)> = [own].into_iter().chain(others).collect();
        for (name, field) in all {
            let bad = mistakes.is_bad(&name);
            field.update(cx, |field, cx| field.set_bad(bad, cx));
        }
    }

    /// The fields of an own price.
    pub fn mine<V: 'static>(
        &self,
        mistakes: &Mistakes,
        add: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
        remove: impl Fn(&mut V, &Entity<PickList>, &mut Context<V>) + Clone + 'static,
        cx: &mut Context<V>,
    ) -> [AnyElement; 2] {
        let own = FormCell::new("Per delivery")
            .close()
            .mistakes(mistakes.at(PRICE))
            .child(self.amount.clone());
        let rows = self.countries.iter().map(|one| {
            let (country, remove) = (one.country.clone(), remove.clone());
            let cross = Button::new(("price-remove", country.entity_id()), "")
                .quiet()
                .soft()
                .icon_only(icons::X)
                .on_click(cx.listener(move |this, _, _, cx| remove(this, &country, cx)));
            let row = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().flex_1().min_w_0().child(one.country.clone()))
                .child(div().flex_none().w(px(104.0)).child(one.amount.clone()))
                .child(div().flex_none().ml(px(-8.0)).mr(px(8.0)).child(cross));
            FormCell::new("")
                .mistakes(mistakes.at(&one.name(cx)))
                .child(row)
        });
        let rows: Vec<FormCell> = rows.collect();
        let more = Button::new("price-add", "Add country")
            .quiet()
            .soft()
            .icon(icons::PLUS)
            .disabled(self.free(cx).is_empty())
            .on_click(cx.listener(move |this, _, window, cx| add(this, window, cx)));
        let rows = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(rows)
            .child(div().flex().ml(px(-8.0)).child(more));
        let others = FormCell::new("Other countries").close().child(rows);
        [own.into_any_element(), others.into_any_element()]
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
pub fn written(smallest: i64, currency: &str) -> String {
    let unit = Money::of(1.0, currency).map_or(100, |unit| unit.amount.max(1));
    let decimals = unit.ilog10() as usize;
    format!("{:.decimals$}", smallest as f64 / unit as f64)
}

/// Reads what somebody typed, in the whole unit of the currency.
pub fn read(text: &str, currency: &str) -> f64 {
    let amount = Money::read(text, currency).filter(|read| read.amount > 0);
    let unit = Money::of(1.0, currency).map_or(100, |unit| unit.amount.max(1));
    amount.map_or(UNREADABLE, |read| read.amount as f64 / unit as f64)
}

/// A price as Blank keeps it.
pub fn kept(own: f64, countries: &BTreeMap<String, f64>, currency: &str) -> Option<HighestPrice> {
    let amount = |units: f64| Some(Money::of(units, currency)?.amount);
    let countries = countries.iter();
    Some(HighestPrice {
        price: amount(own)?,
        countries: countries
            .map(|(name, units)| Some((name.clone(), amount(*units)?)))
            .collect::<Option<_>>()?,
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
