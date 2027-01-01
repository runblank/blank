//! Saves a campaign as a draft, and says who would get it and what it costs about.

use blank_db::{WhatsAppBy, WhatsAppCampaign};
use blank_protocol::whatsapp::{LeftOut, LeftOutWhy, Part};
use blank_whatsapp::{
    Refusal, SaveCampaign, SavedCampaign,
    refusals::campaigns::going_out,
    rules::campaigns::{FEWEST_PEOPLE, Known, check},
};
use serde_json::json;

use super::{
    audience::Reach,
    chosen_by_meta::{self, is_at_meta},
    draft::{Looked, can_wait, look_at},
    kept::{self, object},
};
use crate::whatsapp::{
    functions::{Answer, By, Came, Step, Work, broke, not_allowed, nothing_stops},
    news, reading,
    send::Stands,
};

/// What an agent is told when it changes a campaign that somebody had scheduled: whoever said
/// yes to it hasn't seen it like this.
const A_DRAFT_NOW: &str = "This campaign is a draft again. Start it to send it.";

pub(in crate::whatsapp) async fn save_campaign(
    work: &Work,
    with: SaveCampaign,
    step: Step,
) -> Answer<SaveCampaign> {
    let mut with = with;
    with.name = with.name.trim().to_string();
    let (before, name_taken) = before(work, &with).await?;
    let stands = Stands::now(work).await?;
    let mut known = Known {
        name_taken,
        now: stands.now,
        people: FEWEST_PEOPLE,
        ..Known::default()
    };
    let mut found = Vec::new();
    let looked = look_at(work, &stands, &mut with, &mut known, &mut found).await?;
    let currency = stands.currency().to_string();
    let at_meta = before.clone().filter(is_at_meta);
    let meta_chooses = with.meta_chooses.as_ref().map(|chooses| {
        let (kept, ends, wrong) = chosen_by_meta::kept(chooses, &currency, &stands);
        found.extend(wrong);
        match &at_meta {
            // Its time began with its start.
            Some(row) => found.extend(chosen_by_meta::wrong_end(row, ends, stands.now)),
            None => known.ends = ends,
        }
        object(&kept)
    });
    let wrong = check(&with, &known).into_iter();
    // What Meta has already has to be right.
    found.extend(wrong.filter(|wrong| at_meta.is_some() || !can_wait(work, wrong)));
    let was_scheduled = before
        .as_ref()
        .is_some_and(|row| row.state == "scheduled" || is_at_meta(row));
    if was_scheduled && work.by != By::Hand {
        found.push(Refusal::new(A_DRAFT_NOW).next("start_campaign").warning());
    }
    let warned = nothing_stops(found)?;
    let Some(Looked {
        list,
        template,
        asked,
        reach,
    }) = looked
    else {
        return Err(vec![Refusal::new(blank_db::NOT_SAVED)]);
    };
    let saved = says(&with.name, reach.as_ref());
    if step == Step::Check {
        return Ok((Came::Would(json!(saved)), warned));
    }

    let (name, price) = (with.name.clone(), with.highest_price.map(kept::price));
    let planned_at = with.at.as_deref().and_then(|at| stands.clock.read(at));
    let by_hand = work.by == By::Hand;
    let write = move |row: &mut WhatsAppCampaign| {
        row.name = name;
        (row.template, row.language) = template.map(|row| (row.name, row.language)).unzip();
        row.currency = Some(currency).filter(|currency| !currency.is_empty());
        row.highest_price = price;
        row.meta_chooses = meta_chooses;
        row.edited_at = 0;
        asked.keep(list, row);
        to_drafts(row);
        if by_hand {
            row.planned_at = planned_at;
        }
    };
    if let Some(row) = at_meta {
        if chosen_by_meta::save(work, stands, row, write).await? {
            keep_reach(work, &with.name, reach.as_ref()).await?;
        }
        return Ok((Came::Done(saved), warned));
    }
    put_away(work, before, write).await?;
    keep_reach(work, &with.name, reach.as_ref()).await?;
    news::changed(&work.shared, &[Part::Campaigns, Part::Standing], None);
    Ok((Came::Done(saved), warned))
}

/// Writes the draft as the person, in the place of the one it was before.
async fn put_away(
    work: &Work,
    before: Option<WhatsAppCampaign>,
    write: impl FnOnce(&mut WhatsAppCampaign) + Send + 'static,
) -> Result<(), Vec<Refusal>> {
    let by = WhatsAppBy::Person;
    let Some(before) = before else {
        let mut row = WhatsAppCampaign {
            made_by: work.name().await,
            ..WhatsAppCampaign::default()
        };
        write(&mut row);
        let added = work.db.add_whatsapp_row(by, row).await;
        return added.map(drop).map_err(broke);
    };
    let change = move |row: &mut WhatsAppCampaign| {
        // It can have begun meanwhile.
        if not_begun(row) {
            write(row);
        }
    };
    let row = work.db.change_whatsapp_row(by, &[&before.name], change);
    let row = row.await.map_err(broke)?.ok_or_else(not_allowed)?;
    match row.state.as_str() {
        "draft" => Ok(()),
        _ => Err(vec![going_out()]),
    }
}

/// Whether it can still be changed: it is a draft, or waits for its time.
pub(super) fn not_begun(row: &WhatsAppCampaign) -> bool {
    matches!(row.state.as_str(), "draft" | "scheduled")
}

/// Makes a campaign that hasn't begun a draft. It is still meant for the same time.
pub(super) fn to_drafts(row: &mut WhatsAppCampaign) {
    row.state = "draft".to_string();
    row.state_at = 0;
    row.planned_at = row.goes_out_at.take().or(row.planned_at);
    row.why = None;
    (row.login, row.started_by, row.by_agent) = (None, None, false);
}

/// The draft that is changed, and whether another campaign has the new name.
async fn before(
    work: &Work,
    with: &SaveCampaign,
) -> Result<(Option<WhatsAppCampaign>, bool), Vec<Refusal>> {
    // A name can belong to a campaign that this person doesn't see.
    let own = work.shared.database();
    let own = own.as_ref().unwrap_or(&work.db);
    let named = own.whatsapp_row::<WhatsAppCampaign>(WhatsAppBy::Blank, &[&with.name]);
    let taken = named.await.map_err(broke)?;
    let was = match &with.was {
        Some(was) => was,
        // An agent changes the draft that has the name. A form would say that it has one.
        None if work.by != By::Hand => &with.name,
        None => return Ok((None, taken.is_some())),
    };
    let before = work
        .db
        .whatsapp_row::<WhatsAppCampaign>(WhatsAppBy::Person, &[was]);
    let Some(before) = before.await.map_err(broke)? else {
        return Ok((None, taken.is_some()));
    };
    let taken = taken.is_some_and(|taken| taken.name != before.name);
    let chooses = with.meta_chooses.is_some();
    match before.state.as_str() {
        _ if not_begun(&before) => Ok((Some(before), taken)),
        // Once people get it, who chooses them stays as it is.
        _ if is_at_meta(&before) && (chooses || before.started_at.is_none()) => {
            Ok((Some(before), taken))
        }
        "sending" | "held" => Err(vec![going_out()]),
        _ => Ok((None, true)),
    }
}

/// What a person looks at before it goes out.
fn says(name: &str, reach: Option<&Reach>) -> SavedCampaign {
    let without = reach.into_iter().flat_map(|reach| &reach.left_out);
    SavedCampaign {
        name: name.to_string(),
        people: reach.map_or(0, |reach| reach.found.people),
        left_out: without.map(left_out).collect(),
        cost: reach.and_then(|reach| reach.cost.clone()),
        days: reach.map(Reach::each_day).unwrap_or_default(),
    }
}

/// Why people are left out, as the form says it after their number.
fn left_out(left: &LeftOut) -> (String, u64) {
    let why = match (left.why, left.count) {
        (LeftOutWhy::AskedToStop, _) => "who asked to stop",
        (LeftOutWhy::NoPhone, _) => "with no phone number",
        (LeftOutWhy::UnitedStates, 1) => "with a US number, where Meta doesn't deliver offers",
        (LeftOutWhy::UnitedStates, _) => "with US numbers, where Meta doesn't deliver offers",
        (LeftOutWhy::Twice, _) => "twice in the list",
        (LeftOutWhy::Blocked, _) => "blocked",
        (LeftOutWhy::NoValue, _) => "with an empty column",
    };
    (why.to_string(), left.count)
}

/// Keeps on the row how many would get it.
pub(super) async fn keep_reach(
    work: &Work,
    name: &str,
    reach: Option<&Reach>,
) -> Result<(), Vec<Refusal>> {
    let Some(db) = work.shared.database() else {
        return Ok(());
    };
    let left_out = reach.into_iter().flat_map(|reach| &reach.left_out);
    let left_out = left_out.map(|left| left.count).sum();
    let cost = reach.and_then(|reach| reach.cost.as_ref());
    let cost = cost.map_or(0, reading::ten_thousandths);
    let people = reach.map_or(0, |reach| reach.found.people);
    db.whatsapp_campaign_reaches(name, (people, left_out), cost)
        .await
        .map_err(broke)
}
