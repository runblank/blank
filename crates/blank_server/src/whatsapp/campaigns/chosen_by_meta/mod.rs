//! Campaigns where Meta chooses who of the audience gets it and when, within a budget. They
//! have a life of their own at Meta: what starts, changes and ends them belongs here, and the
//! rest of a campaign is the same for both.

use std::collections::BTreeMap;

use blank_db::{StoredObject, WhatsAppCampaign};
use blank_protocol::whatsapp::{LooksFor, MetaChooses};
use blank_whatsapp::{
    BudgetIs, CampaignAction, ChangeCampaign, EndCampaign, LooksFor as Looks, MetaChooses as Asked,
    Money, Refusal, StartCampaign, ValueFrom,
};
use serde::Deserialize;
use serde_json::Value;

use crate::whatsapp::{functions::Answer, send::Stands};

mod lists;
mod shop;

pub(super) use shop::without_products;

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

/// What is asked of Meta, out of the row of a campaign.
fn asked_of(row: &WhatsAppCampaign) -> Option<MetaChooses> {
    let kept = Value::Object(row.meta_chooses.as_ref()?.0.clone());
    MetaChooses::deserialize(kept).ok()
}

/// The earlier campaign whose people don't get this one.
pub(super) fn after(row: &WhatsAppCampaign) -> Option<String> {
    asked_of(row)?.leave_out
}

/// Where the value of each variable comes from.
fn values_of(row: &WhatsAppCampaign) -> BTreeMap<String, ValueFrom> {
    let kept = Value::Object(row.values.0.clone());
    BTreeMap::deserialize(kept).unwrap_or_default()
}

/// Meta doesn't get these campaigns from Blank yet, so nothing starts, pauses or ends one.
fn not_yet<T>() -> Result<T, Vec<Refusal>> {
    Err(vec![Refusal::new(blank_db::NOT_SAVED)])
}

/// Hands it to Meta, which looks at it before it goes out. `at` is missing for now.
pub(super) fn start(_row: &WhatsAppCampaign, _at: Option<i64>) -> Answer<StartCampaign> {
    not_yet()
}

/// Pauses it at Meta, or lets it go on.
pub(super) fn change(_row: &WhatsAppCampaign, _to: CampaignAction) -> Answer<ChangeCampaign> {
    not_yet()
}

/// Ends it at Meta for good.
pub(super) fn end(_row: &WhatsAppCampaign) -> Answer<EndCampaign> {
    not_yet()
}

/// The same for a campaign that is made from another one: nothing of it is spent.
pub(super) fn anew(kept: StoredObject) -> StoredObject {
    let mut kept = kept;
    if let Some(spent) = kept.0.get_mut("spent") {
        spent["amount"] = 0.into();
    }
    kept
}
