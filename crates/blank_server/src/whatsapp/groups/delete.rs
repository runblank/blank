//! Deleting a group for everybody in it. Its chat stays.

use blank_db::{WHATSAPP_ASKED, WhatsAppBy, WhatsAppGroup, WhatsAppGroupReport, WhatsAppGroupSaid};
use blank_whatsapp::{DeleteGroup, Done, Refusal};
use reqwest::Method;
use serde_json::{Value, json};

use super::{Group, UNKNOWN, answered, refusal, told, went};
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
    meta::MetaError,
    save_number::at_meta,
    send::Stands,
};

pub(in crate::whatsapp) async fn delete_group(
    work: &Work,
    with: DeleteGroup,
    step: Step,
) -> Answer<DeleteGroup> {
    let group = Group::find(work, &with.group).await?;
    let stands = Stands::now(work).await?;
    let never_was = group.row.state == "failed";
    let found = match never_was {
        true => Vec::new(),
        false => group.in_the_way(&stands),
    };
    let warned = nothing_stops(found)?;
    if step == Step::Check {
        let would = json!({ "group": group.row.name, "people": group.row.people });
        return Ok((Came::Would(would), warned));
    }
    if never_was {
        let (by, key) = (WhatsAppBy::Person, [group.row.id.as_str()]);
        let gone = work.db.remove_whatsapp_row::<WhatsAppGroup>(by, &key);
        if !gone.await.map_err(broke)? {
            return Err(not_allowed());
        }
        told(&work.shared, &group.row.id);
    } else {
        delete(work, group, stands.now).await?;
    }
    Ok((Came::Done(Done {}), warned))
}

async fn delete(work: &Work, mut group: Group, now: i64) -> Result<(), Vec<Refusal>> {
    let meta_id = group.made(work).await?;
    let (id, before) = (group.row.id.clone(), group.row.clone());
    let waits = move |row: &mut WhatsAppGroup| {
        (row.state, row.state_at) = ("deleting".to_string(), now);
        (row.request, row.why) = (Some(WHATSAPP_ASKED.to_string()), None);
    };
    // It is written first, so that Postgres says no before Meta hears of it.
    let row = work
        .db
        .change_whatsapp_row(WhatsAppBy::Person, &[&id], waits);
    let row = row.await.map_err(broke)?.ok_or_else(not_allowed)?;
    told(&work.shared, &id);
    let said = async {
        let (meta, _) = at_meta(work, &group.number)?;
        meta.ask(Method::DELETE, &meta_id, &Value::Null).await
    };
    let said = match said.await {
        // Somebody deleted it elsewhere.
        Err(MetaError::No(no)) if no.number == UNKNOWN => {
            let report = WhatsAppGroupReport {
                number: row.number.clone(),
                meta_id,
                request: None,
                at: now,
                what: WhatsAppGroupSaid::Deleted,
            };
            let gone = work.db.whatsapp_group_told(report).await;
            gone.map_err(broke)?;
            told(&work.shared, &id);
            return Ok(());
        }
        said => said,
    };
    let back = move |row: &mut WhatsAppGroup| {
        (row.state, row.state_at) = (before.state, before.state_at);
    };
    answered(&work.db, &id, &said, back).await.map_err(broke)?;
    told(&work.shared, &id);
    if let Err(no) = &said
        && *no != MetaError::NoAnswer
    {
        return Err(vec![refusal(no)]);
    }
    let row = went(work, row).await?;
    match row.why {
        Some(why) if row.state != "deleted" => Err(vec![Refusal::new(why)]),
        _ => Ok(()),
    }
}
