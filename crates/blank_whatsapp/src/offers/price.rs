//! The highest price for an offer, as Meta's service writes it.

use serde_json::{Map, Value, json};

use crate::HighestPrice;

/// The countries that can have a price of their own, by their names on screen and by Meta's
/// codes.
pub const PRICE_COUNTRIES: [(&str, &str); 16] = [
    ("Australia", "AU"),
    ("Bahrain", "BH"),
    ("Canada", "CA"),
    ("India", "IN"),
    ("Indonesia", "ID"),
    ("Kenya", "KE"),
    ("Kuwait", "KW"),
    ("Malaysia", "MY"),
    ("Nepal", "NP"),
    ("New Zealand", "NZ"),
    ("Oman", "OM"),
    ("Qatar", "QA"),
    ("Saudi Arabia", "SA"),
    ("Singapore", "SG"),
    ("Sri Lanka", "LK"),
    ("United Arab Emirates", "AE"),
];

/// Meta's name for paying as little as possible, and never more than the price.
const UP_TO: &str = "LOWEST_COST_WITH_BID_CAP";

/// Meta counts prices for so many deliveries at once.
const DELIVERIES: i64 = 1_000;

/// Meta's code of a country by its name on screen. One that was set at Meta can have only its
/// code.
pub fn price_country(name: &str) -> Option<&str> {
    let is_code = name.len() == 2 && name.bytes().all(|letter| letter.is_ascii_uppercase());
    let known = PRICE_COUNTRIES.iter().find(|(known, _)| *known == name);
    known.map(|(_, code)| *code).or(is_code.then_some(name))
}

fn name_of(code: &str) -> &str {
    let known = PRICE_COUNTRIES.iter().find(|(_, known)| *known == code);
    known.map_or(code, |(name, _)| name)
}

impl HighestPrice {
    /// What a price is called where a template is made or changed.
    pub const AT_META: &'static str = "optimization_spec";

    /// The price as Meta takes it: other countries by how many times the own price they may
    /// cost. Nothing when it is no price, or has a country Meta doesn't know.
    pub fn for_meta(&self) -> Option<Value> {
        let own = Some(self.price).filter(|price| *price > 0)?;
        let mut others = Map::new();
        for (name, price) in &self.countries {
            let times = *price as f64 / own as f64;
            let times = (times * 1e6).round() / 1e6;
            others.insert(price_country(name)?.to_string(), times.into());
        }
        Some(json!({
            "bid_amount": own.checked_mul(DELIVERIES)?,
            "bid_strategy": UP_TO,
            "bid_country_multiplier_overrides": others,
        }))
    }

    /// What takes a price away again, so that Meta's own one counts.
    pub fn none_for_meta() -> Value {
        json!({ "bid_amount": null, "bid_strategy": null })
    }

    /// Reads the price of a template. Nothing when it has none.
    pub fn read(said: &Value) -> Option<HighestPrice> {
        if said["bid_strategy"] != UP_TO {
            return None;
        }
        let amount = said["bid_amount"].as_f64().filter(|amount| *amount > 0.0)?;
        let own = amount / DELIVERIES as f64;
        let times = |code: &str, times: &Value| {
            let price = (own * times.as_f64()?).round() as i64;
            Some((name_of(code).to_string(), price))
        };
        // Meta gives a list and takes an object.
        let mut countries: Vec<(String, i64)> = match &said["bid_country_multiplier_overrides"] {
            Value::Array(all) => all
                .iter()
                .filter_map(|one| times(one["key"].as_str()?, &one["value"]))
                .collect(),
            Value::Object(all) => all.iter().filter_map(|(key, of)| times(key, of)).collect(),
            _ => Vec::new(),
        };
        countries.sort();
        Some(HighestPrice {
            price: own.round() as i64,
            countries,
        })
    }

    /// The price in a country, by its code of two letters.
    pub fn in_country(&self, code: &str) -> i64 {
        let mut others = self.countries.iter();
        let other = others.find(|(name, _)| price_country(name) == Some(code));
        other.map_or(self.price, |(_, price)| *price)
    }

    /// Whether both say the same, in whatever order.
    pub fn is_same(&self, other: &HighestPrice) -> bool {
        let sorted = |price: &HighestPrice| {
            let mut countries = price.countries.clone();
            countries.sort();
            countries
        };
        self.price == other.price && sorted(self) == sorted(other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_comes_back_as_it_was_set() {
        let set = HighestPrice {
            price: 87,
            countries: vec![("Nepal".to_string(), 250), ("FR".to_string(), 99)],
        };
        let sent = set.for_meta().expect("a price");
        assert_eq!(sent["bid_amount"], 87_000);
        let others = &sent["bid_country_multiplier_overrides"];
        assert_eq!(others["NP"], 2.873563);
        assert!(HighestPrice::read(&sent).is_some_and(|read| read.is_same(&set)));
        assert_eq!([set.in_country("NP"), set.in_country("IN")], [250, 87]);
        // As Meta lists it.
        let listed = json!({
            "bid_amount": 87_000,
            "bid_strategy": UP_TO,
            "bid_country_multiplier_overrides": [{ "key": "NP", "value": 1.2 }],
        });
        let read = HighestPrice::read(&listed).expect("a price");
        assert_eq!(read.countries, [("Nepal".to_string(), 104)]);
        assert_eq!(HighestPrice::read(&HighestPrice::none_for_meta()), None);
        let nowhere = HighestPrice {
            countries: vec![("Atlantis".to_string(), 90)],
            ..set
        };
        assert_eq!(nowhere.for_meta(), None);
    }
}
