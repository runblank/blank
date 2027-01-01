//! How many people get a campaign, who is left out and what it costs, in words.

use blank_protocol::whatsapp::{Audience, LeftOut, LeftOutWhy};
use blank_theme::ActiveTheme;
use gpui::{App, FontWeight, HighlightStyle, StyledText};

use crate::whatsapp::parts::amount::{charged, count, rough_cost};

/// `83 people`, or `1 person`.
pub fn people(number: u64) -> String {
    match number {
        1 => "1 person".to_string(),
        many => format!("{} people", count(many)),
    }
}

/// Why others don't get it: `Left out: 2 who asked to stop and 1 with no phone number.`
pub fn left_out(left: &[LeftOut]) -> Option<String> {
    let number = |why: LeftOutWhy| -> u64 {
        let left = left.iter().filter(|left| left.why == why);
        left.map(|left| left.count).sum()
    };
    let us = match number(LeftOutWhy::UnitedStates) {
        1 => (1, "with a US number, where Meta doesn't deliver offers"),
        many => (many, "with US numbers, where Meta doesn't deliver offers"),
    };
    let said = [
        (number(LeftOutWhy::AskedToStop), "who asked to stop"),
        (number(LeftOutWhy::NoPhone), "with no phone number"),
        us,
        (number(LeftOutWhy::Twice), "twice in the list"),
        (number(LeftOutWhy::Blocked), "blocked"),
        (number(LeftOutWhy::NoValue), "with an empty column"),
    ];
    let said = said.into_iter().filter(|(number, _)| *number > 0);
    let said: Vec<String> = said
        .map(|(number, why)| format!("{} {why}", count(number)))
        .collect();
    match said.as_slice() {
        [] => None,
        [only] => Some(format!("Left out: {only}.")),
        [before @ .., last] => Some(format!("Left out: {} and {last}.", before.join(", "))),
    }
}

/// What Meta charges for it: `Meta charges about ₹72.`
pub fn cost(audience: &Audience) -> Option<String> {
    let cost = audience.cost.as_ref()?;
    if cost.amount == 0 && audience.gets_it > 0 {
        let amount = charged(cost.amount, &cost.currency);
        return Some(format!("Meta charges {amount}."));
    }
    let amount = rough_cost(cost.amount, &cost.currency);
    Some(match audience.at_most {
        true => format!("Meta charges {amount} at most."),
        false => format!("Meta charges about {amount}."),
    })
}

/// How many people get it, a little bolder, and the rest of what is said about them.
pub fn summary(number: u64, rest: impl IntoIterator<Item = String>, cx: &App) -> StyledText {
    let number = people(number);
    let strong = 0..number.len();
    let rest: Vec<String> = rest.into_iter().collect();
    let words = match rest.is_empty() {
        true => number,
        // The blank is as wide as half a letter is high.
        false => format!("{number}\u{2002}{}", rest.join(" ")),
    };
    let style = HighlightStyle {
        color: Some(cx.theme().colors.ink),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..HighlightStyle::default()
    };
    StyledText::new(words).with_highlights([(strong, style)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_left_out_is_said_in_one_sentence() {
        let left = |why, count| LeftOut { why, count };
        let (stop, us) = (LeftOutWhy::AskedToStop, LeftOutWhy::UnitedStates);
        assert_eq!(left_out(&[]), None);
        assert_eq!(
            left_out(&[left(us, 1), left(stop, 2)]).as_deref(),
            Some(
                "Left out: 2 who asked to stop and 1 with a US number, where Meta doesn't deliver \
                 offers."
            )
        );
        let all = [left(stop, 1), left(LeftOutWhy::NoPhone, 2), left(us, 3)];
        let said = left_out(&all).unwrap_or_default();
        assert!(said.starts_with("Left out: 1 who asked to stop, 2 with no phone number and 3 "));
        let (twice, empty) = (left(LeftOutWhy::Twice, 3), left(LeftOutWhy::NoValue, 1));
        assert_eq!(
            left_out(&[empty, twice]).as_deref(),
            Some("Left out: 3 twice in the list and 1 with an empty column.")
        );
    }
}
