//! Publishing a flow. There is no review: Meta says at once what is wrong with it.

use blank_db::{WhatsAppBy, WhatsAppFlow};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    FlowAtMeta, FlowStands, PublishFlow, Refusal, Stands, refusals::business::flows_need_verifying,
};
use reqwest::Method;
use serde_json::json;

use super::{copy, now, there};
use crate::whatsapp::{
    files::wont_work,
    functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
    meta::{Meta, MetaError},
    news,
};

pub(in crate::whatsapp) async fn publish_flow(
    work: &Work,
    with: PublishFlow,
    step: Step,
) -> Answer<PublishFlow> {
    let before = there(work, &with.name).await?;
    let state = FlowStands::of(&before.state);
    if matches!(state, FlowStands::Published | FlowStands::SlowedDown) {
        return Ok((stands(&before, state, step), Vec::new()));
    }
    if before.fixed && state == FlowStands::Draft {
        return as_it_stands(work, &before, step).await;
    }
    Err(vec![wont_work("name", &before.name)])
}

/// Publishes a flow that has more in it than Blank knows, the way Meta has it.
async fn as_it_stands(work: &Work, row: &WhatsAppFlow, step: Step) -> Answer<PublishFlow> {
    let Some(id) = &row.meta_id else {
        return Err(vec![wont_work("name", &row.name)]);
    };
    let (account, warned) = ready(work).await?;
    if step == Step::Do {
        allowed(work, &row.name).await?;
        let meta = Meta::of(&work.shared, &account).map_err(no)?;
        go_live(&meta, id).await.map_err(no)?;
        is_out(work, row).await?;
    }
    Ok((stands(row, FlowStands::Published, step), warned))
}

fn stands(row: &WhatsAppFlow, state: FlowStands, step: Step) -> Came<Stands> {
    let stands = Stands {
        name: row.name.clone(),
        state: state.name().to_string(),
    };
    match step {
        Step::Check => Came::Would(json!(stands)),
        Step::Do => Came::Done(stands),
    }
}

/// Gives Meta's id of the account when nothing stands in the way of publishing, and what is
/// only a warning.
async fn ready(work: &Work) -> Result<(String, Vec<Refusal>), Vec<Refusal>> {
    let account = work.db.whatsapp_account(WhatsAppBy::Blank).await;
    let account = account.map_err(broke)?;
    let verified = account.filter(|account| account.verified_at.is_some());
    let found = verified.is_none().then(flows_need_verifying);
    let warned = nothing_stops(found.into_iter().collect())?;
    let account = verified.ok_or_else(|| vec![flows_need_verifying()])?;
    Ok((account.id, warned))
}

/// Lets Postgres say no before Meta hears of it.
async fn allowed(work: &Work, name: &str) -> Result<(), Vec<Refusal>> {
    let by = WhatsAppBy::Person;
    let may = work
        .db
        .change_whatsapp_row::<WhatsAppFlow>(by, &[name], |_| {});
    may.await.map_err(broke)?.map(drop).ok_or_else(not_allowed)
}

/// Keeps that a flow is published.
async fn is_out(work: &Work, before: &WhatsAppFlow) -> Result<(), Vec<Refusal>> {
    let edited_at = before.edited_at;
    let kept = keep(work, &before.name, move |row| {
        row.state_at_meta = Some(FlowStands::Published.name().to_string());
        // Somebody may have changed it again meanwhile.
        if row.edited_at == edited_at {
            row.state = FlowStands::Published.name().to_string();
            row.state_at = now();
            row.why = None;
            row.edited_here = false;
        }
    });
    kept.await?;
    news::changed(&work.shared, &[Part::Flows, Part::Standing], None);
    Ok(())
}

fn no(why: MetaError) -> Vec<Refusal> {
    vec![why.refusal()]
}

async fn keep(
    work: &Work,
    name: &str,
    change: impl FnOnce(&mut WhatsAppFlow) + Send + 'static,
) -> Result<(), Vec<Refusal>> {
    let by = WhatsAppBy::Blank;
    let changed = work.db.change_whatsapp_row(by, &[name], change);
    changed.await.map(drop).map_err(broke)
}

/// Publishes it. When no answer comes, Meta is asked whether it did.
async fn go_live(meta: &Meta<'_>, id: &str) -> Result<(), MetaError> {
    let path = format!("{id}/publish");
    match meta.ask(Method::POST, &path, &json!({})).await {
        Ok(_) => Ok(()),
        Err(MetaError::NoAnswer) => match copy::at_meta(meta, id).await {
            Ok(Some(FlowAtMeta {
                stands: FlowStands::Published,
                ..
            })) => Ok(()),
            _ => Err(MetaError::NoAnswer),
        },
        Err(why) => Err(why),
    }
}
