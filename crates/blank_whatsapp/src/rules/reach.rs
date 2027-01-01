//! What writing to many people costs about, and how many days it takes.

use crate::{Category, Money};

/// The calling code of India, the only country whose prices Blank knows, and their currency.
pub const PRICED: &str = "91";
pub const PRICED_IN: &str = "INR";

/// What Meta charges there for one message, in ten-thousandths of a rupee.
const OFFER: u64 = 8_631;
const OTHER: u64 = 1_150;

/// What this many messages cost about at Meta's prices.
pub fn cost(category: Category, messages: u64) -> Money {
    let each = match category {
        Category::Marketing => OFFER,
        _ => OTHER,
    };
    let paise = messages.saturating_mul(each).saturating_add(50) / 100;
    Money {
        amount: paise.try_into().unwrap_or(i64::MAX),
        currency: PRICED_IN.to_string(),
    }
}

/// How many get it on each day, when `left` more people can be written to first today and `most`
/// on every day after. `always` don't count for that. Empty when nobody has to wait.
pub fn days(always: u64, first: u64, left: u64, most: u64) -> Vec<u64> {
    if first <= left || most == 0 {
        return Vec::new();
    }
    let rest = first - left;
    let mut days = vec![always + left];
    days.extend((0..rest.div_ceil(most)).map(|day| most.min(rest - day * most)));
    days
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rest_goes_out_on_the_next_days() {
        assert!(days(5, 61, 61, 250).is_empty());
        assert_eq!(days(0, 83, 61, 250), [61, 22]);
        assert_eq!(days(3, 600, 0, 250), [3, 250, 250, 100]);
    }

    #[test]
    fn about_what_it_costs() {
        assert_eq!(cost(Category::Marketing, 83).to_string(), "\u{20b9}71.64");
    }
}
