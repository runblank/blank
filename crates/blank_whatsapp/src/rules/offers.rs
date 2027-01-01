//! What can be wrong with the highest price for an offer.

use crate::{
    Money, Refusal, SetOffers,
    rules::address::{NOT_AN_EMAIL, is_email},
};

/// How many times the own price another country may cost.
pub const MOST_TIMES: i64 = 10;

const LIKE: &str = "Enter an amount, like 0.95.";

/// Checks the prices of one template. Zero means Meta's price.
pub fn check_prices(offers: &SetOffers, currency: &str) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    let amount = |units: f64| Money::of(units, currency).filter(|price| price.amount > 0);
    let own = offers.highest_price.filter(|price| *price != 0.0);
    let price = own.and_then(amount);
    if own.is_some() && price.is_none() {
        wrong.push(Refusal::at("highest_price", LIKE));
    }
    for (country, units) in &offers.other_countries {
        let at = format!("other_countries.{country}");
        let Some(other) = amount(*units) else {
            wrong.push(Refusal::at(at, LIKE));
            continue;
        };
        if let Some(price) = &price
            && other.amount > price.amount.saturating_mul(MOST_TIMES)
        {
            let most = Money {
                amount: price.amount.saturating_mul(MOST_TIMES),
                currency: price.currency.clone(),
            };
            let why = format!(
                "Meta allows up to {MOST_TIMES} times your price, {}.",
                most.price()
            );
            wrong.push(Refusal::at(at, why));
        }
    }
    wrong
}

/// Checks who signs the agreement that Meta needs before a price can be set.
pub fn check_signer(name: &str, email: &str) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    if name.trim().is_empty() {
        wrong.push(Refusal::empty("name", "Enter the name."));
    }
    if !is_email(email) {
        wrong.push(Refusal {
            empty: email.trim().is_empty(),
            ..Refusal::at("email", NOT_AN_EMAIL)
        });
    }
    wrong
}
