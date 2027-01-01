//! Amounts of money, counts and file sizes in the words of the WhatsApp screens.

use blank_whatsapp::Money;

/// How one currency is written: its code, its sign, how many digits follow the point, and what
/// its money is called.
struct Currency {
    code: &'static str,
    sign: &'static str,
    decimals: u32,
    name: &'static str,
}

/// The currencies that have a sign of their own here. Any other is written with its code.
const CURRENCIES: &[Currency] = &[
    currency("AUD", "A$", 2, "Australian dollars"),
    currency("BRL", "R$", 2, "Brazilian reais"),
    currency("CAD", "CA$", 2, "Canadian dollars"),
    currency("EUR", "€", 2, "euros"),
    currency("GBP", "£", 2, "pounds"),
    currency("IDR", "Rp", 2, "Indonesian rupiah"),
    currency("INR", "₹", 2, "rupees"),
    currency("JPY", "¥", 0, "yen"),
    currency("KRW", "₩", 0, "won"),
    currency("MXN", "MX$", 2, "Mexican pesos"),
    currency("NGN", "₦", 2, "naira"),
    currency("USD", "$", 2, "US dollars"),
];

const fn currency(
    code: &'static str,
    sign: &'static str,
    decimals: u32,
    name: &'static str,
) -> Currency {
    Currency {
        code,
        sign,
        decimals,
        name,
    }
}

/// An amount with its currency, a whole number of the smallest unit: 1840000 in `INR` is
/// `₹18,400`. What is not a whole amount keeps its decimals: `₹0.86`.
pub fn money(smallest: i64, code: &str) -> String {
    write_money(smallest, code, false)
}

/// A price for one thing, always with its decimals: `₹1.00`.
pub fn price(smallest: i64, code: &str) -> String {
    write_money(smallest, code, true)
}

/// What something costs about: to the whole unit from 10 on, such as `₹94`, and exactly below
/// it, such as `₹7.13`.
pub fn rough_cost(smallest: i64, code: &str) -> String {
    let unit = 10_i64.pow(known(code).map_or(2, |known| known.decimals));
    if smallest.abs() < 10 * unit {
        return price(smallest, code);
    }
    let whole = (smallest.abs() + unit / 2) / unit * unit;
    money(whole * smallest.signum(), code)
}

/// A cost as a figure of its own: as [`rough_cost`] writes it, and `₹0` for nothing.
pub fn cost(smallest: i64, code: &str) -> String {
    match smallest {
        0 => money(0, code).trim().to_string(),
        smallest => rough_cost(smallest, code),
    }
}

/// What one of `count` things cost, when all of them cost `smallest` together. What is less
/// than the smallest coin is said in words.
pub fn each_cost(smallest: i64, count: u64, code: &str) -> String {
    let count = i64::try_from(count).unwrap_or(i64::MAX).max(1);
    match (smallest + count / 2) / count {
        0 => format!("Less than {}", price(1, code)),
        each => price(each, code),
    }
}

/// What something that isn't free costs, in a sentence: `₹0.12`, or `less than $0.01`.
pub fn charged(smallest: i64, code: &str) -> String {
    match smallest {
        0 => format!("less than {}", price(1, code)),
        smallest => price(smallest, code),
    }
}

/// The sign of a currency, for the field of an amount, or else its code.
pub fn sign(code: &str) -> String {
    known(code).map_or_else(|| code.to_ascii_uppercase(), |known| known.sign.to_string())
}

/// What the money of a currency is called in a sentence, such as `US dollars`, or else its code.
pub fn currency_name(code: &str) -> String {
    known(code).map_or_else(|| code.to_ascii_uppercase(), |known| known.name.to_string())
}

/// An amount as it stands in a field, behind the sign of its currency: `18,400`.
pub fn in_field(amount: &Money) -> String {
    let written = money(amount.amount, &amount.currency);
    let start = sign(&amount.currency);
    written.replacen(&start, "", 1).trim().to_string()
}

/// An amount in the whole unit of its currency, as the functions take it: 18400.5 rupees.
pub fn units(amount: &Money) -> f64 {
    amount.plain().parse().unwrap_or_default()
}

fn known(code: &str) -> Option<&'static Currency> {
    CURRENCIES
        .iter()
        .find(|known| known.code.eq_ignore_ascii_case(code))
}

fn write_money(smallest: i64, code: &str, always_decimals: bool) -> String {
    let (sign, decimals) = match known(code) {
        Some(known) => (known.sign.to_string(), known.decimals),
        None => (format!("{} ", code.to_ascii_uppercase()), 2),
    };
    let unit = 10_u64.pow(decimals);
    let (whole, rest) = (
        smallest.unsigned_abs() / unit,
        smallest.unsigned_abs() % unit,
    );
    let minus = if smallest < 0 { "-" } else { "" };
    let whole = if code.eq_ignore_ascii_case("INR") {
        group(whole, 2)
    } else {
        group(whole, 3)
    };
    if decimals > 0 && (always_decimals || rest > 0) {
        let width = decimals as usize;
        format!("{minus}{sign}{whole}.{rest:0width$}")
    } else {
        format!("{minus}{sign}{whole}")
    }
}

/// A count with a comma at each thousand: `1,284`.
pub fn count(number: u64) -> String {
    group(number, 3)
}

/// Puts commas into `number`: before the last three digits, and then at every `step` digits.
/// Rupees go on in steps of two: `2,40,000`.
fn group(number: u64, step: usize) -> String {
    let digits = number.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 2);
    for (at, digit) in digits.chars().enumerate() {
        let left = digits.len() - at;
        if at > 0 && left >= 3 && (left - 3).is_multiple_of(step) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The size of a file: `312 KB`, `1.1 MB`, `24 MB`.
pub fn file_size(bytes: u64) -> String {
    let thousands = ((bytes + 500) / 1000).max(1);
    if thousands < 1000 {
        return format!("{thousands} KB");
    }
    let tenths = (bytes + 50_000) / 100_000;
    match tenths % 10 {
        0 => format!("{} MB", tenths / 10),
        rest => format!("{}.{rest} MB", tenths / 10),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_follow_their_currency() {
        assert_eq!(money(1_840_000, "INR"), "₹18,400");
        assert_eq!(money(24_000_000, "INR"), "₹2,40,000");
        assert_eq!(money(1_234_567_800, "INR"), "₹1,23,45,678");
        assert_eq!(money(86, "INR"), "₹0.86");
        assert_eq!(money(-45_000, "inr"), "-₹450");
        assert_eq!(money(123_456_750, "USD"), "$1,234,567.50");
        assert_eq!(money(1_500, "JPY"), "¥1,500");
        assert_eq!(money(1_250, "CHF"), "CHF 12.50");
        assert_eq!(price(100, "INR"), "₹1.00");
    }

    #[test]
    fn a_rough_cost_rounds_from_ten_on() {
        assert_eq!(rough_cost(713, "INR"), "₹7.13");
        assert_eq!(rough_cost(9_380, "INR"), "₹94");
        assert_eq!(rough_cost(999, "INR"), "₹9.99");
    }

    #[test]
    fn less_than_the_smallest_coin_is_said() {
        assert_eq!(each_cost(26_756, 310, "INR"), "₹0.86");
        assert_eq!(each_cost(10, 71, "USD"), "Less than $0.01");
    }

    #[test]
    fn sizes_go_from_thousands_to_millions() {
        assert_eq!(file_size(12), "1 KB");
        assert_eq!(file_size(312_400), "312 KB");
        assert_eq!(file_size(999_700), "1 MB");
        assert_eq!(file_size(1_140_000), "1.1 MB");
        assert_eq!(file_size(24_000_000), "24 MB");
        assert_eq!(count(1_284), "1,284");
    }
}
