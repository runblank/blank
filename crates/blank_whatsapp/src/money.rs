//! An amount of money.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A whole number of the smallest unit, such as paise, and the currency it is in.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Money {
    pub amount: i64,
    /// The currency's three letters, such as INR.
    pub currency: String,
}

/// How one currency is written: its code, its sign, and how many digits follow the point.
const CURRENCIES: [(&str, &str, u32); 12] = [
    ("AUD", "A$", 2),
    ("BRL", "R$", 2),
    ("CAD", "CA$", 2),
    ("EUR", "€", 2),
    ("GBP", "£", 2),
    ("IDR", "Rp", 2),
    ("INR", "₹", 2),
    ("JPY", "¥", 0),
    ("KRW", "₩", 0),
    ("MXN", "MX$", 2),
    ("NGN", "₦", 2),
    ("USD", "$", 2),
];

/// As a sentence says it: `₹18,400`, or `₹0.86` when it isn't a whole amount. A currency without
/// a sign of its own is written with its code.
impl fmt::Display for Money {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        let known = CURRENCIES
            .iter()
            .find(|(code, ..)| code.eq_ignore_ascii_case(&self.currency));
        let own = format!("{} ", self.currency.to_ascii_uppercase());
        let (sign, decimals) =
            known.map_or((own.as_str(), 2), |(_, sign, decimals)| (*sign, *decimals));
        let (amount, unit) = (self.amount.unsigned_abs(), 10_u64.pow(decimals));
        let minus = if self.amount < 0 { "-" } else { "" };
        write!(out, "{minus}{sign}{}", self.grouped(amount / unit))?;
        match amount % unit {
            0 => Ok(()),
            rest => write!(out, ".{rest:0width$}", width = decimals as usize),
        }
    }
}

impl Money {
    /// Puts commas into the whole part: after three digits, and in rupees then after every two.
    fn grouped(&self, whole: u64) -> String {
        let step = if self.currency.eq_ignore_ascii_case("INR") {
            2
        } else {
            3
        };
        let digits = whole.to_string();
        let mut written = String::new();
        for (at, digit) in digits.chars().enumerate() {
            let left = digits.len() - at;
            if at > 0 && left >= 3 && (left - 3).is_multiple_of(step) {
                written.push(',');
            }
            written.push(digit);
        }
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_follow_their_currency() {
        let written = |amount, currency: &str| {
            let currency = currency.to_string();
            Money { amount, currency }.to_string()
        };
        assert_eq!(written(1_840_000, "INR"), "₹18,400");
        assert_eq!(written(50_000_000, "INR"), "₹5,00,000");
        assert_eq!(written(86, "INR"), "₹0.86");
        assert_eq!(written(123_456_750, "USD"), "$1,234,567.50");
        assert_eq!(written(1_500, "JPY"), "¥1,500");
        assert_eq!(written(1_250, "CHF"), "CHF 12.50");
    }
}
