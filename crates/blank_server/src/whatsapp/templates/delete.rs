//! Deleting templates, at Meta and here.

use blank_db::{WhatsAppBy, WhatsAppTemplate};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    DeleteTemplate, Deleted, Refusal, TemplateState, language_code,
    refusals::templates::{MOST_AT_ONCE, too_many_at_once},
    rules,
};
use reqwest::Method;
use serde_json::{Value, json};

use super::{ToCome, change::key, named, now::Now, picked, row, told::was_approved};
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
    may,
    meta::{Meta, MetaError},
    news,
};

/// Meta's subcode when one of them isn't there.
const NOT_THERE: i64 = 2_593_002;

pub(in crate::whatsapp) async fn delete_template(
    work: &Work,
    with: DeleteTemplate,
    step: Step,
) -> Answer<DeleteTemplate> {
    let mut names = with.names;
    names.sort();
    names.dedup();
    let now = Now::of(work).await?;
    let (mut rows, mut wrong) = (Vec::new(), Vec::new());
    if names.len().max(with.picked.len()) > MOST_AT_ONCE {
        return Err(vec![too_many_at_once()]);
    }
    if names.is_empty() && with.picked.is_empty() {
        wrong.push(Refusal::empty("names", rules::EMPTY));
    }
    for name in &names {
        match named(work, name, with.language.as_deref()).await {
            Ok(found) => rows.extend(found.into_iter().map(|row| (None, row))),
            Err(why) => wrong.extend(why),
        }
    }
    match picked(work, "picked", &with.picked).await {
        Ok(found) => rows.extend(found.into_iter().map(|(at, row)| (Some(at), row))),
        Err(why) => wrong.extend(why),
    }
    let to_come = ToCome::read(work).await?;
    for (at, row) in &rows {
        let mut no = Vec::new();
        if row::state(row) == TemplateState::Disabled {
            no.extend(now.put_away(row));
        }
        no.extend(to_come.need(row));
        if at.is_some() {
            no.iter_mut().for_each(|no| no.at.clone_from(at));
        }
        wrong.append(&mut no);
    }
    let warned = nothing_stops(wrong)?;
    let rows: Vec<WhatsAppTemplate> = rows.into_iter().map(|(_, row)| row).collect();
    names.extend(rows.iter().map(|row| row.name.clone()));
    names.sort();
    names.dedup();
    let deleted = Deleted { deleted: names };
    let keys = rows.iter().map(key).collect();
    may::remove::<WhatsAppTemplate>(&work.db, keys).await?;
    if step == Step::Check {
        return Ok((Came::Would(json!(deleted)), warned));
    }

    let done = delete(work, &now, rows).await;
    news::changed(&work.shared, &[Part::Templates], None);
    done?;
    Ok((Came::Done(deleted), warned))
}

async fn delete(work: &Work, now: &Now, rows: Vec<WhatsAppTemplate>) -> Result<(), Vec<Refusal>> {
    let is_draft = |row: &WhatsAppTemplate| row::state(row) == TemplateState::Draft;
    let (drafts, rows): (Vec<_>, Vec<_>) = rows.into_iter().partition(is_draft);
    for draft in drafts {
        let key = [draft.name.as_str(), draft.language.as_str()];
        let by = WhatsAppBy::Person;
        let gone = work.db.remove_whatsapp_row::<WhatsAppTemplate>(by, &key);
        if !gone.await.map_err(broke)? {
            return Err(not_allowed());
        }
    }
    for some in rows.chunks(MOST_AT_ONCE) {
        let gone = at_meta(work, now, some).await;
        gone.map_err(|no| vec![no.refusal()])?;
        for row in some {
            let since = was_approved(row).then_some(now.at);
            let gone = work
                .db
                .whatsapp_template_deleted(&row.name, &row.language, since);
            gone.await.map_err(broke)?;
        }
    }
    Ok(())
}

/// Deletes templates at Meta. One that isn't there any more is fine too.
async fn at_meta(work: &Work, now: &Now, rows: &[WhatsAppTemplate]) -> Result<(), MetaError> {
    let account = now.account.as_ref().ok_or(MetaError::NoKey)?;
    let meta = Meta::of(&work.shared, &account.id)?;
    let path = format!("{}/message_templates", account.id);
    let mut ids = Vec::new();
    for row in rows {
        match &row.meta_id {
            Some(id) => ids.push(id.clone()),
            None => ids.extend(id_of(&meta, &path, row).await?),
        }
    }
    let delete = async |ids: &[String]| {
        // Meta writes its ids as numbers here.
        let ids: Vec<u64> = ids.iter().filter_map(|id| id.parse().ok()).collect();
        let with = json!({ "hsm_ids": ids });
        match meta.ask(Method::DELETE, &path, &with).await {
            Err(MetaError::No(no)) if no.sub == Some(NOT_THERE) => Ok(false),
            gone => gone.map(|_| true),
        }
    };
    if ids.is_empty() || delete(&ids).await? {
        return Ok(());
    }
    // With one of them missing Meta deletes none.
    for id in &ids {
        delete(std::slice::from_ref(id)).await?;
    }
    Ok(())
}

/// Meta's id of a template that was submitted without an answer.
async fn id_of(
    meta: &Meta<'_>,
    path: &str,
    row: &WhatsAppTemplate,
) -> Result<Option<String>, MetaError> {
    let with = json!({ "name": row.name, "fields": "id,name,language", "limit": MOST_AT_ONCE });
    let said = meta.ask(Method::GET, path, &with).await?;
    let code = language_code(&row.language).unwrap_or(&row.language);
    let same = |found: &&Value| found["name"] == *row.name && found["language"] == code;
    let found = said["data"].as_array().into_iter().flatten().find(same);
    Ok(found.and_then(|found| Some(found["id"].as_str()?.to_string())))
}
