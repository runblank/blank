//! Who of the audience gets it: everyone, or those that Meta chooses within a budget.

use blank_whatsapp::Money;
use gpui::{Context, Div};

use super::CampaignForm;
use crate::whatsapp::{
    offers::price_fields::written,
    parts::amount::{money, sign},
};

impl CampaignForm {
    /// The section "Who gets it", for an offer when Meta can choose. What is chosen stands in
    /// `written.meta_chooses`.
    pub(super) fn who_gets_it(&self, _cx: &mut Context<Self>) -> Option<Div> {
        None
    }

    /// The most one delivery may cost, as the template has it.
    fn template_price(&self) -> Option<i64> {
        let template = self.written.template.as_ref()?;
        Some(template.highest_price.as_ref()?.price)
    }

    /// What stands in the field of the highest price.
    pub fn price_text(&self) -> String {
        if let Some(typed) = &self.by_meta.price {
            return typed.clone();
        }
        let currency = self.currency();
        let own = self.written.highest_price;
        let own = own.and_then(|own| Some(Money::of(own, currency)?.amount));
        let price = own.or_else(|| self.template_price());
        price.map_or_else(String::new, |price| written(price, currency))
    }

    /// What stands in the field of the budget.
    pub fn budget_text(&self) -> String {
        if let Some(typed) = &self.by_meta.budget {
            return typed.clone();
        }
        let chooses = self.written.meta_chooses.as_ref();
        let budget = chooses.filter(|chooses| chooses.budget > 0.0);
        let budget = budget.and_then(|chooses| Money::of(chooses.budget, self.currency()));
        budget.map_or_else(String::new, |it| plain_amount(it.amount, &it.currency))
    }
}

/// An amount as somebody types it: with its commas, and without the sign of the currency.
fn plain_amount(smallest: i64, currency: &str) -> String {
    let written = money(smallest, currency);
    let plain = written.strip_prefix(&sign(currency)).unwrap_or(&written);
    plain.trim_start().to_string()
}
