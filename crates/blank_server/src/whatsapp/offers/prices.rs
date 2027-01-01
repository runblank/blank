//! What an offer costs: Meta's own price, and what Meta expects at other ones.

use blank_db::{Database, WhatsAppAccount, WhatsAppBy};
use blank_protocol::{
    Failure,
    whatsapp::{Estimate, Prices, PricesOf},
};
use blank_whatsapp::{
    Category, Money,
    rules::reach::{PRICED_IN, cost},
};
use reqwest::Method;
use serde_json::{Value, json};

use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        meta::{Meta, MetaError},
        reading::failed,
    },
};

/// How far back Blank looks for what Meta charged, in seconds.
const CHARGED_WITHIN: i64 = 90 * 24 * 60 * 60;

/// The country whose prices Blank knows.
const LISTED: &str = "IN";

/// Meta counts prices and costs for so many deliveries at once.
const DELIVERIES: f64 = 1_000.0;

/// What Meta expects at different highest prices in the country of the business. Nothing when
/// Meta doesn't say, or Blank doesn't know Meta's own price there.
pub(in crate::whatsapp) async fn prices(
    shared: &Shared,
    db: &Database,
    asked: PricesOf,
) -> Result<Option<Prices>, Failure> {
    let account = db.whatsapp_account(WhatsAppBy::Person);
    let Some(account) = account.await.map_err(failed)? else {
        return Ok(None);
    };
    let (Some(country), Some(currency)) = (&account.country, &account.currency) else {
        return Ok(None);
    };
    let Some(price) = at_meta(shared, &account, country, currency).await else {
        return Ok(None);
    };
    Ok(Some(Prices {
        country: country.clone(),
        currency: currency.clone(),
        meta: price,
        estimates: estimates(shared, &account, asked.days).await,
    }))
}

/// What Meta takes for one offer there, as it charged the last ones. Before the first one it is
/// what Meta's list says, where Blank knows it.
async fn at_meta(
    shared: &Shared,
    account: &WhatsAppAccount,
    country: &str,
    currency: &str,
) -> Option<i64> {
    if let Ok(Some(each)) = charged(shared, &account.id, country).await {
        // The same unit as every other price: 0.8631 rupees are 86 paise.
        let unit = Money::of(1.0, currency)?.amount;
        return Some((each * unit as f64).round() as i64);
    }
    let is_listed = country == LISTED && currency == PRICED_IN;
    is_listed.then(|| cost(Category::Marketing, 1).amount)
}

/// What the last offers cost each, without those that had a highest price.
async fn charged(shared: &Shared, account: &str, country: &str) -> Result<Option<f64>, MetaError> {
    let now = unix_secs() as i64;
    let fields = format!(
        "pricing_analytics.start({}).end({now}).granularity(DAILY).country_codes([\"{country}\"])\
         .pricing_types([\"REGULAR\"]).pricing_categories([\"MARKETING\",\"MARKETING_LITE\"])\
         .metric_types([\"COST\",\"VOLUME\"])",
        now - CHARGED_WITHIN
    );
    let meta = Meta::of(shared, account)?;
    let said = meta
        .ask(Method::GET, account, &json!({ "fields": fields }))
        .await?;
    let of = &said["pricing_analytics"]["data"][0]["data_points"];
    let days = of.as_array().into_iter().flatten().filter_map(|day| {
        let (cost, count) = (day["cost"].as_f64()?, day["volume"].as_f64()?);
        (cost > 0.0 && count > 0.0).then_some((day["start"].as_i64()?, cost / count))
    });
    Ok(days.max_by_key(|(start, _)| *start).map(|(_, each)| each))
}

/// What Meta expects at each price, from what happened in the last days.
pub(super) async fn estimates(
    shared: &Shared,
    account: &WhatsAppAccount,
    days: u32,
) -> Vec<Estimate> {
    let asked = async {
        let span = match days {
            0..=1 => "L1D",
            2..=7 => "L7D",
            8..=14 => "L14D",
            _ => "L28D",
        };
        let with = json!({
            "targeting_spec": { "geo_locations": { "countries": [account.country] } },
            "date_interval": span,
        });
        let path = format!("{}/reachestimate", account.id);
        Meta::of(shared, &account.id)?
            .ask(Method::GET, &path, &with)
            .await
    };
    match asked.await {
        Ok(said) => read(&said),
        Err(_) => Vec::new(),
    }
}

/// Reads Meta's estimates, the lowest price first.
fn read(said: &Value) -> Vec<Estimate> {
    let all = said["estimates"].as_array().into_iter().flatten();
    let mut read: Vec<Estimate> = all
        .filter_map(|one| {
            let each = |name: &str| Some((one[name].as_f64()? / DELIVERIES).round() as i64);
            let people = one["users"].as_f64().filter(|people| *people > 0.0)?;
            let out_of_1000 =
                |name: &str| Some((one[name].as_f64()? / people * 1_000.0).round() as u32);
            Some(Estimate {
                price: each("bid_amount")?,
                delivered: (
                    out_of_1000("deliveries_lower_bound")?,
                    out_of_1000("deliveries_upper_bound")?,
                ),
                cost: (each("cost_lower_bound")?, each("cost_upper_bound")?),
            })
        })
        .collect();
    read.sort_by_key(|one| one.price);
    read.dedup_by_key(|one| one.price);
    read
}

/// How many of a thousand get an offer at this price: as Meta expects at the nearest price that
/// isn't higher.
pub(super) fn expected(estimates: &[Estimate], price: i64) -> Option<(u64, u64)> {
    let below = estimates.iter().rfind(|one| one.price <= price);
    let (from, to) = below.or(estimates.first())?.delivered;
    Some((from.into(), to.into()))
}
