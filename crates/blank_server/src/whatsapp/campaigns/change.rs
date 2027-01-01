//! Duplicates a campaign, moves it back to the drafts, and ends it.

use blank_db::{WhatsAppAudiencePage, WhatsAppBy, WhatsAppCampaign};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    CampaignAction, ChangeCampaign, EndCampaign, EndedCampaign, Refusal, Stands,
    refusals::campaigns::going_out,
};
use serde_json::json;

use super::{
    audience::Asked,
    chosen_by_meta::{self, is_at_meta},
    save::{keep_reach, not_begun, to_drafts},
    start::{named, never_began},
};
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work, broke, not_allowed},
    news,
};

pub(in crate::whatsapp) async fn change_campaign(
    work: &Work,
    with: ChangeCampaign,
    step: Step,
) -> Answer<ChangeCampaign> {
    let row = named(work, &with.campaign).await?;
    let row = match with.action {
        CampaignAction::Duplicate => duplicate(work, row, step).await?,
        CampaignAction::MoveToDrafts if row.state == "draft" => row,
        CampaignAction::MoveToDrafts if is_at_meta(&row) => {
            chosen_by_meta::take_back(work, row, step).await?
        }
        CampaignAction::MoveToDrafts if waits(&row) => match step {
            Step::Check => WhatsAppCampaign {
                state: "draft".to_string(),
                ..row
            },
            Step::Do => change(work, &row.name, to_drafts).await?,
        },
        CampaignAction::MoveToDrafts if row.state == "finished" => return Err(vec![is_over()]),
        CampaignAction::MoveToDrafts => return Err(vec![going_out()]),
        CampaignAction::Pause | CampaignAction::Resume if row.meta_chooses.is_some() => {
            return chosen_by_meta::change(work, row, with.action, step).await;
        }
        CampaignAction::Pause | CampaignAction::Resume => return Err(vec![only_by_meta(&row)]),
    };
    let stands = Stands {
        name: row.name,
        state: row.state,
    };
    if step == Step::Check {
        return Ok((Came::Would(json!(stands)), Vec::new()));
    }
    news::changed(&work.shared, &[Part::Campaigns, Part::Standing], None);
    Ok((Came::Done(stands), Vec::new()))
}

pub(in crate::whatsapp) async fn end_campaign(
    work: &Work,
    with: EndCampaign,
    step: Step,
) -> Answer<EndCampaign> {
    let row = named(work, &with.campaign).await?;
    if is_at_meta(&row) {
        return chosen_by_meta::end(work, row, step).await;
    }
    if !not_begun(&row) && row.state != "stopped" {
        return Err(vec![going_out()]);
    }
    let gives = EndedCampaign {
        sent: u64::try_from(row.sent).unwrap_or_default(),
    };
    if step == Step::Check {
        return Ok((Came::Would(json!(gives)), Vec::new()));
    }
    let now = crate::shared::unix_secs() as i64;
    let ends = move |row: &mut WhatsAppCampaign| {
        row.state = "finished".to_string();
        (row.state_at, row.ended_at) = (0, Some(now));
    };
    change(work, &row.name, ends).await?;
    news::changed(&work.shared, &[Part::Campaigns, Part::Standing], None);
    Ok((Came::Done(gives), Vec::new()))
}

/// Whether nobody got it yet: it waits for its time, or Meta stopped it before that.
fn waits(row: &WhatsAppCampaign) -> bool {
    not_begun(row) || never_began(row) || is_at_meta(row) && row.started_at.is_none()
}

/// A campaign that Blank sends can't be paused.
fn only_by_meta(row: &WhatsAppCampaign) -> Refusal {
    let why = "Only a campaign where Meta chooses who gets it can be paused.";
    Refusal::at("do", why).next(match waits(row) {
        true => "move to drafts",
        false => "tell the person",
    })
}

/// Everybody got it, or somebody ended it.
fn is_over() -> Refusal {
    Refusal::new("This campaign is finished. Duplicate it to send it again.").next("duplicate")
}

/// Changes a campaign that hasn't begun, or stands still, as the person.
async fn change(
    work: &Work,
    name: &str,
    change: impl FnOnce(&mut WhatsAppCampaign) + Send + 'static,
) -> Result<WhatsAppCampaign, Vec<Refusal>> {
    let (tell, mut told) = tokio::sync::oneshot::channel();
    let change = move |row: &mut WhatsAppCampaign| {
        let can_be = waits(row) || row.state == "stopped";
        if can_be {
            change(row);
        }
        tell.send(can_be).ok();
    };
    let by = WhatsAppBy::Person;
    let row = work.db.change_whatsapp_row(by, &[name], change).await;
    let row = row.map_err(broke)?.ok_or_else(not_allowed)?;
    match told.try_recv() {
        Ok(true) => Ok(row),
        // It began a moment ago.
        _ => Err(vec![going_out()]),
    }
}

/// The same campaign once more, as a draft.
async fn duplicate(
    work: &Work,
    of: WhatsAppCampaign,
    step: Step,
) -> Result<WhatsAppCampaign, Vec<Refusal>> {
    // A name can belong to a campaign that this person doesn't see.
    let own = work.shared.database();
    let own = own.as_ref().unwrap_or(&work.db);
    let mut name = of.name;
    loop {
        name += ", copy";
        let taken = own.whatsapp_row::<WhatsAppCampaign>(WhatsAppBy::Blank, &[&name]);
        if taken.await.map_err(broke)?.is_none() {
            break;
        }
    }
    let row = WhatsAppCampaign {
        name,
        state: "draft".to_string(),
        template: of.template,
        language: of.language,
        number: of.number,
        list: of.list,
        list_id: of.list_id,
        filters: of.filters,
        by_hand: of.by_hand,
        values: of.values,
        currency: of.currency,
        highest_price: of.highest_price,
        meta_chooses: of.meta_chooses.map(chosen_by_meta::anew),
        ..WhatsAppCampaign::default()
    };
    if step == Step::Check {
        return Ok(row);
    }
    let row = WhatsAppCampaign {
        made_by: work.name().await,
        ..row
    };
    let row = work.db.add_whatsapp_row(WhatsAppBy::Person, row).await;
    let row = row.map_err(broke)?;
    // What isn't there any more is said once somebody opens the draft.
    if let Ok((asked, _)) = Asked::of_row(&work.db, &row).await.map_err(broke)? {
        let page = WhatsAppAudiencePage::default();
        let reach = asked.reach(&work.shared, &work.db, page).await;
        if let Some(reach) = reach.map_err(broke)? {
            keep_reach(work, &row.name, Some(&reach)).await?;
        }
    }
    Ok(row)
}
