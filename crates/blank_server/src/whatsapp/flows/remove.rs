//! Taking a flow away. Meta deletes only what nobody was sent, so one that was published is
//! taken out of use and stays with its answers.

use blank_db::{WhatsAppBy, WhatsAppFlow};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{FlowStands, Refusal, RemoveFlow, Removed, refusals::business::flow_in_use};
use reqwest::Method;
use serde_json::json;

use super::{copy, now, there};
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work, broke, not_allowed},
    may,
    meta::{Meta, MetaError},
    news,
};

pub(in crate::whatsapp) async fn remove_flow(
    work: &Work,
    with: RemoveFlow,
    step: Step,
) -> Answer<RemoveFlow> {
    let row = there(work, &with.name).await?;
    let opens = work.db.whatsapp_template_opens(&row.name).await;
    if let Some(template) = opens.map_err(broke)? {
        return Err(vec![flow_in_use(&template)]);
    }
    let at_meta = row.state_at_meta.as_deref().unwrap_or(&row.state);
    let stands = FlowStands::of(at_meta);
    let done = match stands {
        FlowStands::Draft => "deleted",
        _ => "deprecated",
    };
    let removed = Removed {
        done: done.to_string(),
    };
    may::remove::<WhatsAppFlow>(&work.db, vec![vec![row.name.clone()]]).await?;
    if step == Step::Check {
        return Ok((Came::Would(json!(removed)), Vec::new()));
    }
    let (by, key) = (WhatsAppBy::Person, [row.name.as_str()]);
    if stands == FlowStands::Draft {
        if let Some(id) = &row.meta_id {
            ask(work, Method::DELETE, id, id).await?;
        }
        let gone = work.db.remove_whatsapp_row::<WhatsAppFlow>(by, &key).await;
        if !gone.map_err(broke)? {
            return Err(not_allowed());
        }
    } else if stands != FlowStands::Deprecated {
        if let Some(id) = &row.meta_id {
            ask(work, Method::POST, &format!("{id}/deprecate"), id).await?;
        }
        let change = |row: &mut WhatsAppFlow| {
            let state = || FlowStands::Deprecated.name().to_string();
            (row.state, row.state_at_meta) = (state(), Some(state()));
            row.state_at = now();
            row.why = None;
        };
        // Taking away is what the person was asked for, and not changing.
        let by = WhatsAppBy::Blank;
        let changed = work.db.change_whatsapp_row(by, &key, change).await;
        changed.map_err(broke)?.ok_or_else(not_allowed)?;
    }
    news::changed(&work.shared, &[Part::Flows, Part::Standing], None);
    Ok((Came::Done(removed), Vec::new()))
}

/// Asks Meta for it. A flow that Meta doesn't have any more, or that is out of use already, is
/// as it should be.
async fn ask(work: &Work, method: Method, path: &str, id: &str) -> Result<(), Vec<Refusal>> {
    let account = work.db.whatsapp_account(WhatsAppBy::Blank).await;
    let account = account.map_err(broke)?;
    let no = |why: MetaError| vec![why.refusal()];
    let account = account.ok_or_else(|| no(MetaError::NoKey))?;
    let meta = Meta::of(&work.shared, &account.id).map_err(no)?;
    let Err(why) = meta.ask(method, path, &json!({})).await else {
        return Ok(());
    };
    match copy::at_meta(&meta, id).await {
        Ok(None) => Ok(()),
        Ok(Some(flow)) if flow.stands == FlowStands::Deprecated => Ok(()),
        _ => Err(no(why)),
    }
}
