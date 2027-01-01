//! What a person or an agent sets for offers.

use std::collections::BTreeMap;

use blank_db::{WhatsAppAccount, WhatsAppBy, WhatsAppTemplate};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    HighestPrice, MetaMay, Money, OfferChanges, OffersStand, Refusal, SetOffers, price_country,
    refusals::business::{no_price_agreement, offer_terms},
    rules::offers::check_prices,
};
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{CHANGES, SHARES_TAPS, prices, shares_taps, takes_prices, usual};
use crate::whatsapp::{
    files::wont_work,
    functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
    meta::{Meta, MetaError},
    news,
    templates::offer::{OfferSetting, offer_of, offers_named, set_offer},
};

/// From how many days back Meta estimates what comes of a price.
const ESTIMATED_FROM: u32 = 7;

pub(in crate::whatsapp) async fn set_offers(
    work: &Work,
    with: SetOffers,
    step: Step,
) -> Answer<SetOffers> {
    let account = work.db.whatsapp_account(WhatsAppBy::Blank).await;
    let account = account.map_err(broke)?;
    let account = account.ok_or_else(|| vec![MetaError::NoKey.refusal()])?;
    let templates = match &with.template {
        Some(name) => offers_named(work, name).await?,
        None => Vec::new(),
    };
    let currency = account.currency.clone().unwrap_or_default();
    let warned = nothing_stops(check(&with, &account, &currency))?;
    let set = Setting::new(&with, &account, templates.first(), &currency);
    if step == Step::Check {
        let stands = stands(work, &account, &set).await;
        return Ok((Came::Would(json!(stands)), warned));
    }

    for row in &templates {
        set_offer(work, row, &set.of_template).await?;
    }
    if let Some(changes) = set.of_account {
        let with = json!({ OfferChanges::AT_META: changes.for_meta() });
        keep(work, &account, CHANGES, json!(changes), Some(with)).await?;
    }
    if let Some(shares) = with.share_taps {
        // Meta is told with each offer.
        keep(work, &account, SHARES_TAPS, shares.into(), None).await?;
    }
    news::changed(&work.shared, &[Part::Offers], None);
    Ok((Came::Done(stands(work, &account, &set).await), warned))
}

/// Everything that stands in the way.
fn check(with: &SetOffers, account: &WhatsAppAccount, currency: &str) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    if account.offer_terms_at.is_none() {
        wrong.push(offer_terms());
    }
    let has_price = with.highest_price.is_some() || !with.other_countries.is_empty();
    if has_price && with.template.is_none() {
        wrong.push(Refusal::empty("template", "Choose a template"));
    }
    let wants_price = with.highest_price.is_some_and(|price| price != 0.0);
    if (wants_price || !with.other_countries.is_empty()) && !takes_prices(account) {
        wrong.push(no_price_agreement());
    }
    wrong.extend(check_prices(with, currency));
    let unknown = with.other_countries.keys();
    let unknown = unknown.filter(|name| price_country(name).is_none());
    wrong.extend(unknown.map(|name| wont_work(&format!("other_countries.{name}"), name)));
    wrong
}

/// What is set, and how all of it stands then.
struct Setting {
    of_account: Option<OfferChanges>,
    of_template: OfferSetting,
    will_be: SetOffers,
    price: Option<i64>,
}

impl Setting {
    /// What Meta may do is meant for one template when it is named, and otherwise for all.
    fn new(
        with: &SetOffers,
        account: &WhatsAppAccount,
        template: Option<&WhatsAppTemplate>,
        currency: &str,
    ) -> Setting {
        let (changes, price) = template.map(offer_of).unwrap_or_default();
        let before = changes.unwrap_or_else(|| usual(account));
        let changes = with.meta_may.map(|may| before.with(may));
        let new_price = match template {
            Some(_) => highest(with, price.as_ref(), currency),
            None => None,
        };
        let price = new_price.clone().unwrap_or(price);
        let units = |amount: i64| Some(amount as f64 / Money::of(1.0, currency)?.amount as f64);
        let countries = price.iter().flat_map(|price| &price.countries);
        Setting {
            of_account: changes.filter(|_| template.is_none()),
            of_template: OfferSetting {
                changes: changes.filter(|_| template.is_some()),
                price: new_price,
            },
            will_be: SetOffers {
                meta_may: Some(MetaMay::from(changes.unwrap_or(before))),
                share_taps: Some(with.share_taps.unwrap_or_else(|| shares_taps(account))),
                template: with.template.clone(),
                highest_price: template
                    .and_then(|_| units(price.as_ref().map_or(0, |price| price.price))),
                other_countries: countries
                    .filter_map(|(name, price)| Some((name.clone(), units(*price)?)))
                    .collect(),
            },
            price: price.map(|price| price.price),
        }
    }
}

/// The price that is set, or nothing in its place for Meta's own one. Other countries alone are
/// set beside the price that is there.
fn highest(
    with: &SetOffers,
    before: Option<&HighestPrice>,
    currency: &str,
) -> Option<Option<HighestPrice>> {
    let amount = |units: f64| Money::of(units, currency).map_or(0, |money| money.amount);
    let countries = |of: &BTreeMap<String, f64>| {
        let all = of
            .iter()
            .map(|(name, units)| (name.clone(), amount(*units)));
        all.collect()
    };
    match with.highest_price {
        Some(0.0) => Some(None),
        Some(units) => Some(Some(HighestPrice {
            price: amount(units),
            countries: countries(&with.other_countries),
        })),
        None if with.other_countries.is_empty() => None,
        None => before.map(|before| {
            Some(HighestPrice {
                price: before.price,
                countries: countries(&with.other_countries),
            })
        }),
    }
}

/// The settings with what Meta expects of the price.
async fn stands(work: &Work, account: &WhatsAppAccount, set: &Setting) -> OffersStand {
    let estimate = match set.price {
        Some(price) => {
            let estimates = prices::estimates(&work.shared, account, ESTIMATED_FROM).await;
            prices::expected(&estimates, price)
        }
        None => None,
    };
    OffersStand {
        settings: set.will_be.clone(),
        estimate,
    }
}

/// Keeps one setting for all offers and tells Meta. It is put back when Meta says no.
async fn keep(
    work: &Work,
    account: &WhatsAppAccount,
    name: &'static str,
    value: Value,
    tell: Option<Value>,
) -> Result<(), Vec<Refusal>> {
    let put = |value: Option<Value>| {
        move |row: &mut WhatsAppAccount| {
            let offers: &mut Map<String, Value> = &mut row.offers;
            match value {
                Some(value) => offers.insert(name.to_string(), value),
                None => offers.remove(name),
            };
        }
    };
    let by = WhatsAppBy::Person;
    let kept = work
        .db
        .change_whatsapp_row(by, &[&account.id], put(Some(value)));
    kept.await.map_err(broke)?.ok_or_else(not_allowed)?;
    let Some(with) = tell else {
        return Ok(());
    };
    let told = async {
        let meta = Meta::of(&work.shared, &account.id)?;
        meta.ask(Method::POST, &account.id, &with).await
    };
    if let Err(no) = told.await {
        let before = account.offers.get(name).cloned();
        let by = WhatsAppBy::Blank;
        let back = work.db.change_whatsapp_row(by, &[&account.id], put(before));
        back.await.map_err(broke)?;
        return Err(vec![no.refusal()]);
    }
    Ok(())
}
