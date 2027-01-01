//! Sends a campaign to the people who should have got it and didn't.

use blank_db::{WhatsAppBy, WhatsAppCampaign};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    Refusal, SendRest, SentRest, StartCampaign,
    refusals::{
        campaigns::{nobody_waits, rest_waits_for_template},
        chats::held_back,
    },
};
use serde_json::json;

use super::{
    audience::Asked,
    ready::troubles,
    save::not_begun,
    start::{named, never_began, start_campaign, starts},
};
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
    news,
    prices::PriceList,
    send::{Stands, Stops},
};

pub(in crate::whatsapp) async fn send_rest(
    work: &Work,
    with: SendRest,
    step: Step,
) -> Answer<SendRest> {
    let row = named(work, &with.campaign).await?;
    if never_began(&row) && row.meta_chooses.is_none() {
        return all_of_it(work, row.name, step).await;
    }
    if not_begun(&row) || row.meta_chooses.is_some() {
        return Err(vec![nobody_waits()]);
    }
    let found = Asked::of_row(&work.db, &row).await.map_err(broke)?;
    let (asked, template) = found.map_err(|gone| vec![gone.why()])?;
    let stands = Stands::now(work).await?;
    let rest = work.db.whatsapp_rest(&row.name).await;
    let rest = rest.map_err(broke)?;
    // While it goes out, the ones who wait get it anyway.
    let stopped = row.state == "stopped";
    let wait = if stopped { rest.wait } else { 0 };
    let people = (wait + rest.again).unsigned_abs();
    let stops = troubles(&stands, &asked.number, &template).into_iter();
    let mut found: Vec<Refusal> = stops
        .map(|(stops, why)| match stops {
            Stops::TemplatePaused => rest_waits_for_template(),
            _ => why,
        })
        .collect();
    if people == 0 {
        let again = rest.again_at.map(|at| held_back(at, &stands.clock));
        found.push(again.unwrap_or_else(nobody_waits));
    }
    let warned = nothing_stops(found)?;
    let others = i64::from(row.left_out) + i64::from(row.failed) - rest.again;
    let gives = SentRest {
        going_out: people,
        left_out: others.max(0).unsigned_abs(),
    };
    if step == Step::Check {
        let of = |(phone, wait, again)| (phone, if stopped { wait + again } else { again });
        let them: Vec<(String, u64)> = rest.phones.into_iter().map(of).collect();
        let prices = PriceList::now(&work.shared, &work.db).await;
        let cost = asked.cost(&them, prices.map_err(broke)?.as_ref());
        let would = json!({
            "people": people,
            "left_out": gives.left_out,
            "cost": cost.map(|(cost, _)| cost),
        });
        return Ok((Came::Would(would), warned));
    }

    let Some(own) = work.shared.database() else {
        return Err(vec![Refusal::new(blank_db::NOT_SAVED)]);
    };
    // Nobody may be left whose message says that it can't go on.
    own.whatsapp_turns_back(&row.name).await.map_err(broke)?;
    let (stood, starts) = (row.state.clone(), starts(work).await);
    let change = move |row: &mut WhatsAppCampaign| {
        if row.state == stood && stood != "held" {
            row.state = "sending".to_string();
            starts(row);
        }
    };
    let by = WhatsAppBy::Person;
    let changed = work.db.change_whatsapp_row(by, &[&row.name], change).await;
    changed.map_err(broke)?.ok_or_else(not_allowed)?;
    if rest.again > 0 {
        let again = own.whatsapp_held_back_again(&row.name).await;
        again.map_err(broke)?;
    }
    work.shared.whatsapp.campaigns.wake();
    news::changed(&work.shared, &[Part::Campaigns, Part::Standing], None);
    Ok((Came::Done(gives), warned))
}

/// Meta stopped it before its time came, so nobody got it yet.
async fn all_of_it(work: &Work, campaign: String, step: Step) -> Answer<SendRest> {
    let now = StartCampaign {
        campaign: campaign.clone(),
        at: None,
    };
    let (came, warned) = start_campaign(work, now, step).await?;
    let gives = match came {
        Came::Would(would) => return Ok((Came::Would(would), warned)),
        Came::Done(_) => named(work, &campaign).await?,
    };
    let count = |count: i32| u64::try_from(count).unwrap_or_default();
    let gives = SentRest {
        going_out: count(gives.people),
        left_out: count(gives.left_out),
    };
    Ok((Came::Done(gives), warned))
}
