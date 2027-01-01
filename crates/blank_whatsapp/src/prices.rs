//! What Meta charges for messages and calls, as its published lists say.
//!
//! Meta changes them on the first day of a quarter at most and shows the new ones a month
//! before. `packaging/whatsapp_prices.py` fetches them and says what to do then.

use crate::Category;

/// Each list with the day it begins, the newest first.
const LISTS: [(&str, &str); 1] = [("2027-01-01", include_str!("prices/2027-01-01.csv"))];

/// What Meta charges for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charge {
    Template(Category),
    Reply,
    /// A minute of a call that the business makes.
    CallMinute,
}

/// What one costs in a country on a day like `2027-01-31`, in ten-thousandths of the currency.
/// Nothing when Meta has no list in this currency. A day before the oldest list counts as its
/// first one.
pub fn list_price(charge: Charge, country: &str, currency: &str, day: &str) -> Option<u64> {
    let [.., oldest] = &LISTS;
    let list = LISTS.iter().find(|(from, _)| *from <= day);
    let (_, list) = list.unwrap_or(oldest);
    let mut lines = list.lines().filter(|line| !line.starts_with('#'));
    let column = lines.next()?.split(',').position(|name| name == currency)?;
    // The last line is the one for every country that no other names.
    let mut market = None;
    for line in lines {
        market = Some(line);
        let countries = line.split(',').nth(1)?;
        if countries.split(' ').any(|code| code == country) {
            break;
        }
    }
    let price = market?
        .split(',')
        .nth(column)?
        .split(' ')
        .nth(match charge {
            Charge::Template(Category::Marketing) => 0,
            Charge::Template(Category::Utility) => 1,
            Charge::Template(Category::Authentication) => 2,
            Charge::Reply => 3,
            Charge::CallMinute => 4,
        })?;
    let price: f64 = price.parse().ok()?;
    Some((price * 10_000.0).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_found_by_country_and_currency() {
        let offer = Charge::Template(Category::Marketing);
        let price = |charge, country, currency| list_price(charge, country, currency, "2027-02-01");
        assert_eq!(price(offer, "IN", "INR"), Some(8_631));
        assert_eq!(price(Charge::Reply, "IN", "INR"), Some(1_150));
        assert_eq!(price(Charge::CallMinute, "IN", "INR"), Some(3_885));
        assert_eq!(price(offer, "US", "USD"), Some(250));
        // One that no market names, and a currency without a list.
        assert_eq!(price(offer, "IS", "USD"), Some(604));
        assert_eq!(price(offer, "IN", "CHF"), None);
        assert_eq!(list_price(offer, "IN", "INR", "2026-11-01"), Some(8_631));
    }
}
