//! Campaigns where Meta chooses who of the audience gets it and when, within a budget. They
//! have a life of their own at Meta: what starts, changes and ends them belongs here, and the
//! rest of a campaign is the same for both.

use blank_protocol::whatsapp::{LooksFor, MetaChooses};
use blank_whatsapp::{BudgetIs, LooksFor as Looks, MetaChooses as Asked, Money, Refusal};

use crate::whatsapp::send::Stands;

/// What is asked of Meta as the row of a campaign keeps it, with its end and what is wrong.
pub(super) fn kept(
    asked: &Asked,
    currency: &str,
    stands: &Stands,
) -> (MetaChooses, Option<i64>, Vec<Refusal>) {
    let amount = |amount| Money {
        amount,
        currency: currency.to_string(),
    };
    let mut wrong = Vec::new();
    let written = asked.ends.as_deref();
    let ends = written.and_then(|ends| stands.clock.read(ends));
    if ends.is_none() && (written.is_some() || asked.budget_is == BudgetIs::InTotal) {
        wrong.push(Refusal::at("meta_chooses.ends", "Choose a date."));
    }
    let kept = MetaChooses {
        looks_for: match asked.looks_for {
            Looks::Deliveries => LooksFor::MostDeliveries,
            Looks::LinkTaps => LooksFor::MostLinkTaps,
        },
        // What isn't an amount is refused by the rules.
        budget: Money::of(asked.budget, currency).unwrap_or_else(|| amount(0)),
        each_day: asked.budget_is == BudgetIs::EachDay,
        spent: amount(0),
        starts: stands.now,
        ends,
        leave_out: asked.leave_out_campaign.clone(),
    };
    (kept, ends, wrong)
}
