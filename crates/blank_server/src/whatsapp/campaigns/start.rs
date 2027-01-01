//! Sends a campaign now, or on a day and at a time.

use blank_db::{WhatsAppBy, WhatsAppCampaign};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    Refusal, StartCampaign, StartedCampaign,
    refusals::campaigns::{going_out, nobody_waits},
    rules::campaigns::in_the_past,
};
use serde_json::{Value, json};

use super::{chosen_by_meta, ready::Ready, save::not_begun};
use crate::whatsapp::{
    functions::{Answer, By, Came, Step, Work, broke, not_allowed, nothing_stops},
    news,
    send::{Stands, Stops},
};

/// The campaign with this name, as the person sees it.
pub(super) async fn named(work: &Work, name: &str) -> Result<WhatsAppCampaign, Vec<Refusal>> {
    let row = work.db.whatsapp_row(WhatsAppBy::Person, &[name.trim()]);
    let none = || {
        vec![Refusal::at(
            "campaign",
            "There is no campaign with this name.",
        )]
    };
    row.await.map_err(broke)?.ok_or_else(none)
}

/// Whether it stands still and nobody was ever in it, because Meta stopped it before its time.
pub(super) fn never_began(row: &WhatsAppCampaign) -> bool {
    row.state == "stopped" && row.started_at.is_none()
}

pub(in crate::whatsapp) async fn start_campaign(
    work: &Work,
    with: StartCampaign,
    step: Step,
) -> Answer<StartCampaign> {
    let row = named(work, &with.campaign).await?;
    let chosen = row.meta_chooses.is_some();
    if !chosen && !not_begun(&row) && !never_began(&row) {
        return Err(vec![match row.state.as_str() {
            "sending" | "held" => going_out(),
            _ => nobody_waits(),
        }]);
    }
    let stands = Stands::now(work).await?;
    let at = match with.at.as_deref() {
        Some(written) => match stands.clock.read(written) {
            Some(at) if at > stands.now => Some(at),
            Some(_) => return Err(vec![in_the_past()]),
            None => return Err(vec![Refusal::at("at", "Choose a date.")]),
        },
        None => None,
    };
    if chosen {
        return chosen_by_meta::start(work, stands, row, at, step).await;
    }
    let goes_out_at = at.unwrap_or(stands.now);
    let stands = Stands {
        now: goes_out_at,
        ..stands
    };
    let ready = Ready::look(work, &stands, &row).await?;
    let mut ready = ready.map_err(|gone| vec![gone.why()])?;
    let troubles = std::mem::take(&mut ready.troubles).into_iter();
    let mut found: Vec<Refusal> = troubles
        .map(|(stops, why)| match stops {
            // Until then somebody can put it right.
            Stops::NoMoney | Stops::Disconnected if at.is_some() => why.warning(),
            _ => why,
        })
        .collect();
    found.append(&mut ready.wrong);
    if ready.reach.found.people == 0 {
        found.push(nobody_waits());
    }
    let warned = nothing_stops(found)?;
    if step == Step::Check {
        return Ok((Came::Would(would(&ready, goes_out_at)), warned));
    }

    if let Some(gone) = ready.files(work).await.map_err(broke)? {
        return Err(vec![gone]);
    }
    let starts = starts(work).await;
    let change = move |row: &mut WhatsAppCampaign| {
        if not_begun(row) || never_began(row) {
            row.state = "scheduled".to_string();
            row.goes_out_at = Some(goes_out_at);
            starts(row);
        }
    };
    let by = WhatsAppBy::Person;
    let row = work.db.change_whatsapp_row(by, &[&row.name], change).await;
    let mut row = row.map_err(broke)?.ok_or_else(not_allowed)?;
    if at.is_none() {
        ready.begin(work, &row.name).await.map_err(broke)?;
        row = named(work, &row.name).await?;
    }
    work.shared.whatsapp.campaigns.wake();
    news::changed(&work.shared, &[Part::Campaigns, Part::Standing], None);
    let gives = StartedCampaign {
        name: row.name,
        state: row.state,
        goes_out_at: row.goes_out_at.unwrap_or(goes_out_at),
    };
    Ok((Came::Done(gives), warned))
}

/// Writes onto a campaign who lets it go out.
pub(super) async fn starts(work: &Work) -> impl FnOnce(&mut WhatsAppCampaign) + Send + use<> {
    let (name, login) = (work.name().await, work.person.login().to_string());
    let by_agent = work.by != By::Hand;
    move |row| {
        (row.started_by, row.login, row.by_agent) = (name, Some(login), by_agent);
        (row.state_at, row.why, row.ended_at) = (0, None, None);
    }
}

fn would(ready: &Ready, goes_out_at: i64) -> Value {
    let reach = &ready.reach;
    let left_out: u64 = reach.left_out.iter().map(|left| left.count).sum();
    json!({
        "people": reach.found.people,
        "left_out": left_out,
        "cost": reach.cost,
        "days": reach.each_day(),
        "goes_out_at": goes_out_at,
    })
}
