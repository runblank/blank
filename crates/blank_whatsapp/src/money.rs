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

/// The currencies with a sign of their own.
const SIGNS: [(&str, &str); 12] = [
    ("AUD", "A$"),
    ("BRL", "R$"),
    ("CAD", "CA$"),
    ("EUR", "€"),
    ("GBP", "£"),
    ("IDR", "Rp"),
    ("INR", "₹"),
    ("JPY", "¥"),
    ("KRW", "₩"),
    ("MXN", "MX$"),
    ("NGN", "₦"),
    ("USD", "$"),
];

fn sign(code: &str) -> Option<&'static str> {
    let known = SIGNS
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(code));
    known.map(|(_, sign)| *sign)
}

/// How many digits of a currency follow the point.
pub fn decimals(code: &str) -> u32 {
    match code.to_ascii_uppercase().as_str() {
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX"
        | "UYI" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        _ => 2,
    }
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

    /// The amount in the whole unit, brought to the nearest one the currency has.
    pub fn near(units: f64, currency: &str) -> Option<Money> {
        let unit = 10_f64.powi(decimals(currency) as i32);
        Money::of((units * unit).round() / unit, currency)
    }

    /// The sign of its currency, or the code of one without a sign.
    pub fn sign(&self) -> &str {
        sign(&self.currency).unwrap_or(&self.currency)
    }

    /// As a program reads it, with nothing but digits and a point: `3200.00`.
    pub fn plain(&self) -> String {
        let decimals = decimals(&self.currency) as usize;
        let units = self.amount as f64 / 10_f64.powi(decimals as i32);
        format!("{units:.decimals$}")
    }

    /// Reads what somebody typed, such as `18,400`, `₹0.95` or `12,50`. An empty field is no
    /// amount, and neither is what can be read in two ways, such as `1.234`.
    pub fn read(typed: &str, currency: &str) -> Option<Money> {
        let typed = typed.trim();
        let sign = sign(currency).unwrap_or_default();
        let (whole, part) = split_typed(typed.strip_prefix(sign).unwrap_or(typed).trim())?;
        let units = format!("{}.{part}0", ungrouped(whole)?);
        Money::of(units.parse().ok()?, currency)
    }

    /// As the price of one thing, always with its decimals: `₹1.00`.
    pub fn price(&self) -> String {
        self.written(true)
    }

    fn written(&self, always_decimals: bool) -> String {
        let sign = sign(&self.currency).map_or_else(
            || format!("{} ", self.currency.to_ascii_uppercase()),
            str::to_string,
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

/// What was typed, before and behind its decimal sign: the comma or point with one or two digits
/// behind it at the end.
fn split_typed(typed: &str) -> Option<(&str, &str)> {
    let Some(last) = typed.rfind([',', '.']) else {
        return Some((typed, ""));
    };
    let (sign, behind) = (&typed[last..=last], &typed[last + 1..]);
    let is_decimal = matches!(behind.len(), 1 | 2) && is_number(behind);
    match is_decimal {
        // The same sign can't stand between groups too.
        true => (!typed[..last].contains(sign)).then_some((&typed[..last], behind)),
        // Without decimals only commas and spaces are known to stand between groups.
        false => (!typed.contains('.')).then_some((typed, "")),
    }
}

/// The digits of a whole number that can be written in groups, such as `18,400`, `5,00,000` or
/// `18 400`. Nothing when they are no groups of a number.
fn ungrouped(whole: &str) -> Option<String> {
    let mut signs = whole.chars().filter(|letter| !letter.is_ascii_digit());
    let sign = signs.next();
    if signs.any(|other| Some(other) != sign) {
        return None;
    }
    let groups: Vec<&str> = match sign {
        Some(sign) if matches!(sign, ',' | '.') || sign.is_whitespace() => {
            whole.split(sign).collect()
        }
        Some(_) => return None,
        None => vec![whole],
    };
    let fits = match groups.as_slice() {
        [alone] => !alone.is_empty(),
        [first, between @ .., last] => {
            (1..=3).contains(&first.len())
                && !first.starts_with('0')
                && between.iter().all(|group| matches!(group.len(), 2 | 3))
                && last.len() == 3
        }
        [] => false,
    };
    fits.then(|| groups.concat())
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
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
        assert_eq!(written(1_250, "CLP"), "CLP 1,250");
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
        assert_eq!(read("12,50"), Some(1_250));
        assert_eq!(read("12,5"), Some(1_250));
        assert_eq!(read("1,23,456.50"), Some(12_345_650));
        assert_eq!(read("2.400,50"), Some(240_050));
        assert_eq!(read("18 400"), Some(1_840_000));
        for no_amount in [
            "", "abc", "1.234", "-5", "1.2.3", "1,23,45", "0,125", "12,5000", "12,", ",50",
            "1,234,5",
        ] {
            assert_eq!(read(no_amount), None, "{no_amount}");
        }
        assert_eq!(Money::of(0.755, "INR"), None);
        assert_eq!(Money::of(f64::NAN, "INR"), None);
    }
}
