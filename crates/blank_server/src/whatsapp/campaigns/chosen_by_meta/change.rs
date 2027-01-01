//! What a person does with a campaign that Meta has: another start, a pause, going on, its end,
//! and taking it back.

use blank_db::{WhatsAppBy, WhatsAppCampaign};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    CampaignAction, ChangeCampaign, Chooses, ChosenHas, EndCampaign, EndedCampaign, Refusal,
    Stands as StandsNow, StartCampaign, StartedCampaign, Turns, refusals::campaigns::nobody_waits,
    rules::campaigns::too_short,
};
use reqwest::Method;
use serde_json::{Value, json};

use super::{
    AtMeta, asked_of,
    hand_over::{SOON, chooses, forget},
    lists, would, write,
};
use crate::{
    shared::unix_secs,
    whatsapp::{
        campaigns::save::to_drafts,
        functions::{Answer, Came, Step, Work, broke, not_allowed},
        may,
        meta::{Meta, MetaError},
        news,
        send::Stands,
    },
};

/// Whether Meta has it, or looks at it right now.
pub(super) fn at_meta(row: &WhatsAppCampaign) -> bool {
    row.meta_id.is_some() || row.state == "in review"
}

/// Whether Meta has it and it isn't over, so that it can be changed there.
pub(in crate::whatsapp::campaigns) fn is_at_meta(row: &WhatsAppCampaign) -> bool {
    row.meta_chooses.is_some()
        && at_meta(row)
        && !matches!(row.state.as_str(), "draft" | "finished")
}

/// People get it already, so that only its budget, its end and its people can change.
fn runs() -> Refusal {
    Refusal::new("Only the budget, the end and who gets it can change while it runs.")
        .next("end_campaign, then a duplicate with the change")
}

/// Changes the row as the person, then tells Meta, and puts the row back when Meta didn't do it.
/// When nobody knows whether it did, what Meta has is read again until it can be.
pub(super) async fn change_both(
    work: &Work,
    before: &WhatsAppCampaign,
    change: impl FnOnce(&mut WhatsAppCampaign) + Send + 'static,
    spec: Value,
) -> Result<WhatsAppCampaign, Vec<Refusal>> {
    let changed = work
        .db
        .change_whatsapp_row(WhatsAppBy::Person, &[&before.name], change);
    let changed = changed.await.map_err(broke)?.ok_or_else(not_allowed)?;
    let told = match spec.as_object().is_some_and(|spec| spec.is_empty()) {
        true => Ok(()),
        false => tell(work, before, &spec).await,
    };
    if let Err(no) = told {
        let (by, before) = (WhatsAppBy::Blank, before.clone());
        let name = changed.name.clone();
        let back = move |row: &mut WhatsAppCampaign| *row = before;
        let back = work.db.change_whatsapp_row(by, &[&name], back);
        back.await.map_err(broke)?;
        if no == MetaError::NoAnswer {
            work.shared.whatsapp.at_meta.look_until_known(&name);
        }
        news::changed(&work.shared, &[Part::Campaigns], None);
        return Err(vec![no.refusal()]);
    }
    work.shared.whatsapp.at_meta.wake(&changed.name);
    news::changed(&work.shared, &[Part::Campaigns, Part::Standing], None);
    Ok(changed)
}

async fn tell(work: &Work, row: &WhatsAppCampaign, spec: &Value) -> Result<(), MetaError> {
    let account = work.db.whatsapp_account(WhatsAppBy::Blank).await;
    let account = account.map_err(|_| MetaError::NotReached)?;
    let meta = Meta::of(&work.shared, &account.ok_or(MetaError::NoKey)?.id)?;
    // Its answer hasn't come yet.
    let id = row.meta_id.as_ref().ok_or(MetaError::NoAnswer)?;
    change_at_meta(&meta, id, spec).await
}

/// Tells Meta a change of the campaign with this id. When the answer gets lost, the campaign
/// says whether Meta made it.
pub(super) async fn change_at_meta(
    meta: &Meta<'_>,
    id: &str,
    spec: &Value,
) -> Result<(), MetaError> {
    let with = json!({ Chooses::AT_META: spec });
    match meta.ask(Method::POST, id, &with).await {
        Err(MetaError::NoAnswer) => {}
        said => return said.map(drop),
    }
    let fields = json!({ "fields": format!("status,{}", Chooses::AT_META) });
    match meta.ask(Method::GET, id, &fields).await {
        Ok(said) if ChosenHas::took(&said, spec) => Ok(()),
        _ => Err(MetaError::NoAnswer),
    }
}

/// Lets one begin at another time that hasn't begun.
pub(super) async fn new_start(
    work: &Work,
    stands: &Stands,
    row: WhatsAppCampaign,
    at: Option<i64>,
    step: Step,
) -> Answer<StartCampaign> {
    if row.state == "finished" {
        return Err(vec![nobody_waits()]);
    }
    let Some(before) = asked_of(&row).filter(|_| row.started_at.is_none()) else {
        return Err(vec![runs()]);
    };
    let mut after = before.clone();
    after.starts = at.unwrap_or(stands.now + SOON);
    let short = too_short(after.starts, after.ends);
    if let Some(short) = short {
        return Err(vec![short]);
    }
    let gives = StartedCampaign {
        name: row.name.clone(),
        state: row.state.clone(),
        goes_out_at: after.starts,
    };
    if step == Step::Check {
        let would = would(
            row.people.into(),
            row.left_out.into(),
            &after,
            &stands.clock,
        );
        return Ok((Came::Would(would), Vec::new()));
    }
    // Its number and its list stay, so it doesn't matter here what they are.
    let of = |asked| chooses(asked, &Default::default(), "");
    let spec = of(&after).for_change(&of(&before));
    let change = move |row: &mut WhatsAppCampaign| {
        row.goes_out_at = Some(after.starts);
        write(row, &after, &AtMeta::of(row));
    };
    change_both(work, &row, change, spec).await?;
    Ok((Came::Done(gives), Vec::new()))
}

/// Pauses it, or lets it go on.
pub(in crate::whatsapp::campaigns) async fn change(
    work: &Work,
    row: WhatsAppCampaign,
    action: CampaignAction,
    step: Step,
) -> Answer<ChangeCampaign> {
    if matches!(row.state.as_str(), "draft" | "rejected" | "finished") || !at_meta(&row) {
        return Err(vec![nobody_waits()]);
    }
    let pause = action == CampaignAction::Pause;
    let state = match row.state.as_str() {
        // Meta looks at it first all the same.
        "in review" => "in review",
        _ if pause => "paused",
        "paused" if row.started_at.is_none() => "scheduled",
        "paused" => "sending",
        same => same,
    };
    let gives = StandsNow {
        name: row.name.clone(),
        state: state.to_string(),
    };
    if step == Step::Check {
        let mut says = json!(gives);
        if !pause && let Some(mut asked) = asked_of(&row) {
            if !asked.each_day {
                asked.budget.amount = (asked.budget.amount - asked.spent.amount).max(0);
            }
            let clock = Stands::now(work).await?.clock;
            says = would(row.people.into(), row.left_out.into(), &asked, &clock);
            says["state"] = json!(gives.state);
        }
        return Ok((Came::Would(says), Vec::new()));
    }
    let (turns, state) = (
        if pause { Turns::Off } else { Turns::On },
        state.to_string(),
    );
    let change = move |row: &mut WhatsAppCampaign| {
        if row.state != state {
            (row.state, row.state_at, row.why) = (state, 0, None);
        }
    };
    change_both(work, &row, change, turns.for_meta()).await?;
    Ok((Came::Done(gives), Vec::new()))
}

/// Ends it for good. Nobody else gets it.
pub(in crate::whatsapp::campaigns) async fn end(
    work: &Work,
    row: WhatsAppCampaign,
    step: Step,
) -> Answer<EndCampaign> {
    if row.state == "finished" {
        return Err(vec![nobody_waits()]);
    }
    let gives = EndedCampaign {
        sent: u64::try_from(row.sent).unwrap_or_default(),
    };
    if step == Step::Check {
        return Ok((Came::Would(json!(gives)), Vec::new()));
    }
    let now = unix_secs() as i64;
    let change = move |row: &mut WhatsAppCampaign| {
        row.state = "finished".to_string();
        (row.state_at, row.ended_at, row.why) = (0, Some(now), None);
        if let Some(asked) = asked_of(row) {
            let at_meta = AtMeta {
                list: None,
                ..AtMeta::of(row)
            };
            write(row, &asked, &at_meta);
        }
    };
    change_both(work, &row, change, Turns::ToItsEnd.for_meta()).await?;
    if let Some(list) = AtMeta::of(&row).list
        && let Ok(Some(account)) = work.db.whatsapp_account(WhatsAppBy::Blank).await
        && let Ok(meta) = Meta::of(&work.shared, &account.id)
    {
        lists::forget(&meta, &list).await;
    }
    Ok((Came::Done(gives), Vec::new()))
}

/// Takes one back that nobody got yet, so that it is a draft again.
pub(in crate::whatsapp::campaigns) async fn take_back(
    work: &Work,
    row: WhatsAppCampaign,
    step: Step,
) -> Result<WhatsAppCampaign, Vec<Refusal>> {
    if row.started_at.is_some() {
        return Err(vec![runs()]);
    }
    if step == Step::Check {
        let state = "draft".to_string();
        return Ok(WhatsAppCampaign { state, ..row });
    }
    let Some(own) = work.shared.database() else {
        return Err(vec![Refusal::new(blank_db::NOT_SAVED)]);
    };
    may::change(&work.db, &[&row.name], to_drafts).await?;
    forget(&work.shared, &own, &row).await?;
    let back = own.change_whatsapp_row(WhatsAppBy::Blank, &[&row.name], to_drafts);
    let back = back.await.map_err(broke)?.ok_or_else(not_allowed)?;
    own.whatsapp_forget_choices(&row.name)
        .await
        .map_err(broke)?;
    let people = (
        row.people.unsigned_abs().into(),
        row.left_out.unsigned_abs().into(),
    );
    let reaches = own.whatsapp_campaign_reaches(&row.name, people, row.cost);
    reaches.await.map_err(broke)?;
    Ok(back)
}
