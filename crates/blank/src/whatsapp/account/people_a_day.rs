//! How many people a business can write to first in a day, as the steps Meta raises it by.

use blank_protocol::whatsapp::Account;
use blank_theme::ActiveTheme;
use gpui::{App, Div, FontWeight, div, prelude::*, px};

use crate::whatsapp::parts::amount::count;

/// The steps in their order. After them comes no limit.
const STEPS: [u32; 4] = [250, 2_000, 10_000, 100_000];

/// On which step the account stands. Without a limit it is the one after the last.
fn step_of(people_a_day: Option<u32>) -> usize {
    let Some(most) = people_a_day else {
        return STEPS.len();
    };
    let reached = STEPS.iter().filter(|step| **step <= most).count();
    reached.saturating_sub(1)
}

/// What has to happen before Meta raises it. Meta wants half of what is allowed now to be used
/// within seven days, except from a business that it still has to verify.
fn next_step(step: usize, verified: bool) -> Option<String> {
    let now = *STEPS.get(step)?;
    let next = STEPS.get(step + 1).map(|next| count((*next).into()));
    let raises = match &next {
        Some(next) => format!("Meta raises this to {next}"),
        None => "Meta removes the limit".to_string(),
    };
    if step == 0 {
        return (!verified).then(|| format!("{raises} once it has verified your business."));
    }
    let half = count(u64::from(now / 2));
    Some(format!(
        "{raises} once you've written to {half} people in 7 days and your quality is good."
    ))
}

/// How many were written to today, the steps, and how the next one is reached.
pub(super) fn people_a_day(account: &Account, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let stands = step_of(account.people_a_day);
    let names = STEPS.map(|step| count(step.into())).into_iter();
    let steps = names.chain(["No limit".to_string()]).enumerate();
    let steps = steps.map(|(at, name)| {
        let bar = if at <= stands {
            colors.main
        } else {
            colors.fill
        };
        div()
            .flex_1()
            .pt(px(7.0))
            .border_t(px(4.0))
            .border_color(bar)
            .when(at == stands, |this| {
                this.font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.ink)
            })
            .child(name)
    });
    let today = count(account.people_today.into());
    div()
        .flex_1()
        .min_w_0()
        .text_color(colors.soft)
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.ink)
                .child("People you can message first in a day"),
        )
        .child(format!("{today} so far today, across all your numbers."))
        .child(
            div()
                .flex()
                .gap(px(4.0))
                .mt(px(11.0))
                .mb(px(7.0))
                .text_size(px(12.0))
                .line_height(px(16.0))
                .children(steps),
        )
        .children(next_step(stands, account.verified_at.is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_step_wants_half_of_this_one() {
        assert_eq!(step_of(Some(250)), 0);
        assert_eq!(step_of(Some(2_000)), 1);
        // A step Meta no longer gives counts as the one below it.
        assert_eq!(step_of(Some(1_000)), 0);
        assert_eq!(step_of(None), 4);
        let next = next_step(2, true).unwrap_or_default();
        assert!(next.contains("100,000") && next.contains("5,000 people"));
        let last = next_step(3, true).unwrap_or_default();
        assert!(last.starts_with("Meta removes the limit") && last.contains("50,000 people"));
        assert_eq!(next_step(4, true), None);
    }
}
