//! Submits a campaign to Meta, which looks at it before it goes out.

use blank_db::{WhatsAppBy, WhatsAppCampaign};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    Refusal, StartCampaign, StartedCampaign,
    refusals::campaigns::not_turned_on,
    rules::campaigns::{too_few, too_short},
};
use serde_json::json;

use super::{
    AtMeta, asked_of,
    change::{at_meta, new_start, take_back},
    hand_over::{SOON, forget, hand_over, template_of},
    write,
};
use crate::whatsapp::{
    campaigns::{
        ready::Ready,
        save::to_drafts,
        start::{named, starts as goes_out_by},
    },
    files::wont_work,
    functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
    news, offers, reading,
    send::{Stands, Stops},
};

/// Hands it to Meta. `at` is missing for now.
pub(in crate::whatsapp::campaigns) async fn start(
    work: &Work,
    stands: Stands,
    row: WhatsAppCampaign,
    at: Option<i64>,
    step: Step,
) -> Answer<StartCampaign> {
    let rejected = row.state == "rejected";
    if at_meta(&row) && !rejected {
        return new_start(work, &stands, row, at, step).await;
    }
    let account = stands.account.clone().unwrap_or_default();
    let starts = at.unwrap_or(stands.now + SOON);
    let mut asked = asked_of(&row).ok_or_else(|| vec![Refusal::new(blank_db::NOT_SAVED)])?;
    asked.starts = starts;
    let stands = Stands {
        now: starts,
        ..stands
    };
    let ready = Ready::look(work, &stands, &row).await?;
    let mut ready = ready.map_err(|gone| vec![gone.why()])?;
    let people = ready.reach.found.people;
    let mut found: Vec<Refusal> = std::mem::take(&mut ready.troubles)
        .into_iter()
        .map(|(stops, why)| match stops {
            // Until then somebody can put it right.
            Stops::NoMoney if at.is_some() => why.warning(),
            _ => why,
        })
        .collect();
    found.append(&mut ready.wrong);
    found.extend((!offers::meta_chooses(&account)).then(not_turned_on));
    found.extend(too_few(people));
    found.extend(too_short(starts, asked.ends));
    let lists = work.db.whatsapp_list_columns().await.map_err(broke)?;
    let list = lists.into_iter().find(|list| list.id == ready.asked.list);
    let names = list.and_then(|list| list.columns.into_iter().next());
    let names = Vec::from_iter(names.map(|(name, _)| name));
    let mut warned = nothing_stops(found)?;
    // A value that is missing is said already.
    warned.extend(template_of(&row, &ready.template, &names).err());
    let warned = nothing_stops(warned)?;
    let left_out: u64 = ready.reach.left_out.iter().map(|left| left.count).sum();
    if step == Step::Check {
        let would = json!({
            "people": people,
            "left_out": left_out,
            "cost": asked.budget,
            "each_day": asked.each_day,
            "goes_out_at": starts,
        });
        return Ok((Came::Would(would), warned));
    }

    if let Some(gone) = ready.files(work).await.map_err(broke)? {
        return Err(vec![gone]);
    }
    let Some(own) = work.shared.database() else {
        return Err(vec![Refusal::new(blank_db::NOT_SAVED)]);
    };
    let Some(_alone) = work.shared.whatsapp.handing.begin(&row.name) else {
        return Err(vec![wont_work("campaign", &row.name)]);
    };
    if rejected {
        // Meta doesn't look at the same one twice.
        take_back(work, row.clone(), Step::Do).await?;
    }
    let by = goes_out_by(work).await;
    let change = move |row: &mut WhatsAppCampaign| {
        if matches!(row.state.as_str(), "draft" | "scheduled") {
            row.state = "scheduled".to_string();
            row.goes_out_at = Some(starts);
            let at_meta = AtMeta {
                names,
                template: None,
                ..AtMeta::of(row)
            };
            write(row, &asked, &at_meta);
            by(row);
        }
    };
    let changed = work
        .db
        .change_whatsapp_row(WhatsAppBy::Person, &[&row.name], change);
    changed.await.map_err(broke)?.ok_or_else(not_allowed)?;
    // Who is in it is read from the list as the person, and stays like that.
    let about = ready
        .reach
        .cost
        .as_ref()
        .map_or(0, reading::ten_thousandths);
    ready.begin(work, &row.name).await.map_err(broke)?;
    let waits = |row: &mut WhatsAppCampaign| {
        row.state = "in review".to_string();
        (row.state_at, row.started_at, row.cost) = (0, None, 0);
    };
    let waiting = own.change_whatsapp_row(WhatsAppBy::Blank, &[&row.name], waits);
    let waiting = waiting.await.map_err(broke)?.ok_or_else(not_allowed)?;
    if let Err(no) = hand_over(&work.shared, &own, &waiting).await {
        let now = named(work, &row.name).await?;
        forget(&work.shared, &own, &now).await.ok();
        let back = own.change_whatsapp_row(WhatsAppBy::Blank, &[&row.name], to_drafts);
        back.await.map_err(broke)?;
        let gone = own.whatsapp_forget_choices(&row.name).await;
        gone.map_err(broke)?;
        let reaches = own.whatsapp_campaign_reaches(&row.name, (people, left_out), about);
        reaches.await.map_err(broke)?;
        news::changed(&work.shared, &[Part::Campaigns], None);
        return Err(no);
    }
    work.shared.whatsapp.at_meta.wake(&row.name);
    news::changed(&work.shared, &[Part::Campaigns, Part::Standing], None);
    let row = named(work, &row.name).await?;
    let gives = StartedCampaign {
        name: row.name,
        state: row.state,
        goes_out_at: row.goes_out_at.unwrap_or(starts),
    };
    Ok((Came::Done(gives), warned))
}
