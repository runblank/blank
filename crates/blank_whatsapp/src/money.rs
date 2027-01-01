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

fn known(code: &str) -> Option<&'static (&'static str, &'static str, u32)> {
    CURRENCIES
        .iter()
        .find(|(known, ..)| known.eq_ignore_ascii_case(code))
}

fn decimals(code: &str) -> u32 {
    known(code).map_or(2, |(.., decimals)| *decimals)
}

/// As a sentence says it: `₹18,400`, or `₹0.86` when it isn't a whole amount. A currency without
/// a sign of its own is written with its code.
impl fmt::Display for Money {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        out.write_str(&self.written(false))
    }
}

impl Money {
    /// An amount in the whole unit, such as 18400.5 rupees. Nothing when it is no amount, or
    /// finer than the currency.
    pub fn of(units: f64, currency: &str) -> Option<Money> {
        let exact = units * 10_f64.powi(decimals(currency) as i32);
        let amount = exact.round();
        let fits = (exact - amount).abs() < 1e-3 && amount.abs() < 1e15;
        fits.then(|| Money {
            amount: amount as i64,
            currency: currency.to_string(),
        })
    }

    /// Reads what somebody typed, such as `18,400` or `₹0.95`. An empty field is no amount.
    pub fn read(typed: &str, currency: &str) -> Option<Money> {
        let sign = known(currency).map_or("", |(_, sign, _)| *sign);
        let typed = typed.trim();
        let digits: String = typed
            .strip_prefix(sign)
            .unwrap_or(typed)
            .chars()
            .filter(|letter| *letter != ',' && !letter.is_whitespace())
            .collect();
        let (whole, part) = digits.split_once('.').unwrap_or((&digits, "0"));
        let is_number =
            |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        let fits = is_number(whole) && is_number(part) && part.len() <= 2;
        fits.then(|| digits.parse().ok())
            .flatten()
            .and_then(|units| Money::of(units, currency))
    }

    /// As the price of one thing, always with its decimals: `₹1.00`.
    pub fn price(&self) -> String {
        self.written(true)
    }

    fn written(&self, always_decimals: bool) -> String {
        let known = known(&self.currency);
        let sign = known.map_or_else(
            || format!("{} ", self.currency.to_ascii_uppercase()),
            |(_, sign, _)| sign.to_string(),
        );
        let decimals = decimals(&self.currency);
        let (amount, unit) = (self.amount.unsigned_abs(), 10_u64.pow(decimals));
        let minus = if self.amount < 0 { "-" } else { "" };
        let whole = self.grouped(amount / unit);
        match amount % unit {
            0 if !always_decimals || decimals == 0 => format!("{minus}{sign}{whole}"),
            rest => format!(
                "{minus}{sign}{whole}.{rest:0width$}",
                width = decimals as usize
            ),
        }
    }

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
        let one = Money {
            amount: 100,
            currency: "INR".to_string(),
        };
        assert_eq!(one.price(), "₹1.00");
    }

    #[test]
    fn typed_amounts_are_read() {
        let read = |typed: &str| Money::read(typed, "INR").map(|money| money.amount);
        assert_eq!(read("18,400"), Some(1_840_000));
        assert_eq!(read("₹ 0.95"), Some(95));
        assert_eq!(read("18400.5"), Some(1_840_050));
        for no_amount in ["", "abc", "1.234", "-5", "1.2.3"] {
            assert_eq!(read(no_amount), None, "{no_amount}");
        }
        assert_eq!(Money::of(0.755, "INR"), None);
        assert_eq!(Money::of(f64::NAN, "INR"), None);
    }
}
