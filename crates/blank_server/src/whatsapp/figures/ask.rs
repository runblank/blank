//! Asks Meta what it counted, day by day.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use blank_db::{WhatsAppCallDay, WhatsAppCostDay, WhatsAppDays, WhatsAppMessageDay};
use jiff::Timestamp;
use reqwest::Method;
use serde_json::{Value, json};

use super::{DAY, Meta, MetaError};

/// How many days of prices are asked for at once. Each has a row for every country and kind.
const AT_ONCE: i64 = 60 * DAY;

/// For how many countries the messages of one number are asked for at most.
const MOST_COUNTRIES: usize = 40;

/// What Meta calls the messages of each kind, in chats and in groups. It doesn't count both kinds
/// of received ones at once.
const KINDS: [(&str, &str); 4] = [
    ("template", "0,101"),
    ("reply", "2,102"),
    ("received", "100"),
    ("received", "103"),
];

/// Who is asked about.
pub(super) struct Asking<'a> {
    pub(super) meta: Meta<'a>,
    pub(super) account: &'a str,
    pub(super) currency: Option<String>,
    /// The names of the numbers by the digits of their phone numbers.
    pub(super) numbers: &'a BTreeMap<String, String>,
}

impl Asking<'_> {
    /// Asks for one of the account's fields and gives its days. Those that the span cuts off are
    /// left out.
    async fn days(
        &self,
        field: &str,
        (since, until): (i64, i64),
        with: &str,
    ) -> Result<(Value, Vec<(String, Value)>), MetaError> {
        let fields = format!("{field}.start({since}).end({until}){with}");
        let asked = json!({ "fields": fields });
        let mut said = self.meta.ask(Method::GET, self.account, &asked).await?;
        let mut found = said[field].take();
        // Some of them come as a list with one thing in it.
        if found["data"].is_array() {
            found = found["data"][0].take();
        }
        let days = found["data_points"].as_array_mut().map(std::mem::take);
        let days = days.into_iter().flatten().filter_map(|point| {
            let start = point["start"].as_i64()?;
            let end = point["end"].as_i64().unwrap_or(start + DAY);
            let whole = start > since && end <= until;
            whole.then(|| Some((day(start)?, point)))?
        });
        let days = days.collect();
        Ok((found, days))
    }

    /// The name of the number a row is about. Nothing when it isn't in Blank.
    fn number(&self, said: &Value) -> Option<String> {
        let phone = text(said, "phone_number").or_else(|| text(said, "phone"))?;
        self.numbers.get(&blank_whatsapp::digits(&phone)).cloned()
    }

    /// What Meta charged.
    pub(super) async fn costs(
        &self,
        (since, until): (i64, i64),
    ) -> Result<Vec<WhatsAppCostDay>, MetaError> {
        let with = ".granularity(DAILY)\
            .dimensions([\"PHONE\",\"COUNTRY\",\"PRICING_CATEGORY\",\"PRICING_TYPE\"])\
            .metric_types([\"COST\",\"VOLUME\"])";
        let mut all = BTreeMap::new();
        let mut had = BTreeSet::new();
        let mut from = since;
        loop {
            let to = (from + AT_ONCE).min(until);
            let (_, mut days) = self.days("pricing_analytics", (from, to), with).await?;
            days.retain(|(day, _)| !had.contains(day));
            for (day, said) in days {
                self.add_cost(&mut all, day.clone(), &said);
                had.insert(day);
            }
            if to == until {
                return Ok(all.into_values().collect());
            }
            // The day on which this part ended is whole in the next one, also when it has 25
            // hours.
            from = to - 2 * DAY;
        }
    }

    fn add_cost(
        &self,
        all: &mut BTreeMap<(String, String, &str, String, bool), WhatsAppCostDay>,
        day: String,
        said: &Value,
    ) {
        let messages = said["volume"].as_i64().unwrap_or_default();
        let Some(number) = self.number(said).filter(|_| messages > 0) else {
            return;
        };
        let category = match text(said, "pricing_category").unwrap_or_default() {
            name if name.contains("MARKETING") => "marketing",
            name if name.contains("UTILITY") => "utility",
            name if name.contains("AUTHENTICATION") => "authentication",
            _ => "reply",
        };
        let country = text(said, "country").unwrap_or_default();
        let how = text(said, "pricing_type").unwrap_or_default();
        let free = how.to_ascii_uppercase().starts_with("FREE");
        let key = (day, number, category, country, free);
        let sum = all.entry(key.clone()).or_insert_with(|| {
            let (day, number, category, country, free) = key;
            WhatsAppCostDay {
                day,
                number,
                category: category.to_string(),
                country,
                free,
                ..WhatsAppCostDay::default()
            }
        });
        sum.messages += messages;
        if how.eq_ignore_ascii_case("FREE_ENTRY_POINT") {
            sum.after_ad += messages;
        }
        if let Some(cost) = said["cost"].as_f64() {
            sum.cost += cost;
            sum.currency.clone_from(&self.currency);
        }
    }

    /// The calls, and what Meta charged for them.
    pub(super) async fn calls(&self, span: (i64, i64)) -> Result<WhatsAppDays, MetaError> {
        let with = ".granularity(DAILY).dimensions([\"phone\",\"country\",\"direction\"])\
            .metric_types([\"COST\",\"COUNT\",\"AVERAGE_DURATION\"])";
        let (_, days) = self.days("call_analytics", span, with).await?;
        let mut all = WhatsAppDays::default();
        for (day, said) in days {
            let calls = said["count"].as_i64().unwrap_or_default();
            let Some(number) = self.number(&said).filter(|_| calls > 0) else {
                continue;
            };
            let country = text(&said, "country").unwrap_or_default();
            let from_customer = said["direction"] == "USER_INITIATED";
            if !from_customer {
                let cost = said["cost"].as_f64();
                all.costs.push(WhatsAppCostDay {
                    day: day.clone(),
                    number: number.clone(),
                    category: "call".to_string(),
                    country: country.clone(),
                    messages: calls,
                    cost: cost.unwrap_or_default(),
                    currency: self.currency.clone().filter(|_| cost.is_some()),
                    ..WhatsAppCostDay::default()
                });
            }
            let each = said["average_duration"].as_f64().unwrap_or_default();
            all.calls.push(WhatsAppCallDay {
                day,
                number,
                from_customer,
                country,
                calls,
                seconds: (each * calls as f64).round() as i64,
            });
        }
        Ok(all)
    }

    /// How many messages each number sent and received. Meta gives a country only when it is
    /// asked for that one alone, so the likely ones are asked for until nothing is left over.
    pub(super) async fn messages(
        &self,
        span: (i64, i64),
        likely: &[String],
    ) -> Result<Vec<WhatsAppMessageDay>, MetaError> {
        let mut all: HashMap<_, (i64, i64)> = HashMap::new();
        for (phone, number) in self.numbers {
            for (kind, types) in KINDS {
                let with = format!(
                    ".granularity(DAY).phone_numbers([\"{phone}\"]).product_types([{types}])"
                );
                let (found, days) = self.days("analytics", span, &with).await?;
                let mut left = counts(days);
                let said = found["country_codes"].as_array().into_iter().flatten();
                let mut countries: Vec<&str> = said.filter_map(Value::as_str).collect();
                let likely = likely.iter().map(String::as_str);
                let more: Vec<&str> = likely.filter(|one| !countries.contains(one)).collect();
                countries.extend(more);
                let mut add = |day: &str, country: &str, (sent, delivered): (i64, i64)| {
                    let key = (day.to_string(), number, kind, country.to_string());
                    let sum = all.entry(key).or_default();
                    *sum = (sum.0 + sent, sum.1 + delivered);
                };
                for country in countries.into_iter().take(MOST_COUNTRIES) {
                    if left.is_empty() {
                        break;
                    }
                    let with = format!("{with}.country_codes([\"{country}\"])");
                    let (_, days) = self.days("analytics", span, &with).await?;
                    for (day, count) in counts(days) {
                        add(&day, country, count);
                        take(&mut left, &day, count);
                    }
                }
                for (day, count) in &left {
                    add(day, "", *count);
                }
            }
        }
        let days = all.into_iter().map(|(of, (sent, delivered))| {
            let (day, number, kind, country) = of;
            WhatsAppMessageDay {
                day,
                number: number.clone(),
                kind: kind.to_string(),
                country,
                sent,
                delivered,
            }
        });
        Ok(days.collect())
    }
}

/// How many were sent and delivered on each day that had any.
fn counts(days: Vec<(String, Value)>) -> BTreeMap<String, (i64, i64)> {
    let count = |said: &Value, name: &str| said[name].as_i64().unwrap_or_default();
    let days = days.into_iter().map(|(day, said)| {
        let counts = (count(&said, "sent"), count(&said, "delivered"));
        (day, counts)
    });
    days.filter(|(_, counts)| *counts != (0, 0)).collect()
}

/// Takes the messages of one country off what is left of a day.
fn take(left: &mut BTreeMap<String, (i64, i64)>, day: &str, (sent, delivered): (i64, i64)) {
    if let Some(rest) = left.get_mut(day) {
        *rest = ((rest.0 - sent).max(0), (rest.1 - delivered).max(0));
        if *rest == (0, 0) {
            left.remove(day);
        }
    }
}

/// The countries of these messages, the one with the most first.
pub(super) fn by_volume(costs: &[WhatsAppCostDay]) -> Vec<String> {
    let mut volume: HashMap<&str, i64> = HashMap::new();
    for cost in costs.iter().filter(|cost| !cost.country.is_empty()) {
        *volume.entry(&cost.country).or_default() += cost.messages;
    }
    let mut countries: Vec<_> = volume.into_iter().collect();
    countries.sort_by_key(|(country, messages)| (-messages, *country));
    let names = countries.into_iter().map(|(name, _)| name.to_string());
    names.collect()
}

fn text(said: &Value, name: &str) -> Option<String> {
    said[name].as_str().map(str::to_string)
}

/// The day that begins at this moment, where the account is. Its midnight is in the evening
/// before by UTC east of Greenwich, and in the morning of the same day west of it.
fn day(start: i64) -> Option<String> {
    const WEST: i64 = 10 * 60 * 60;
    let later = if start.rem_euclid(DAY) > WEST { DAY } else { 0 };
    let day = Timestamp::from_second(start + later).ok()?;
    Some(day.strftime("%F").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_the_one_where_the_account_is() {
        // January 1, 2027 in London, Kolkata, Auckland, New York and Honolulu.
        let midnight = 1_798_761_600;
        for hours in [0.0, 5.5, 13.0, -5.0, -10.0] {
            let start = midnight - (hours * 3_600.0) as i64;
            assert_eq!(day(start).as_deref(), Some("2027-01-01"), "{hours}");
        }
    }
}
