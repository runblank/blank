//! Groups of templates as Meta has them. Blank's own groups are brought in step with them
//! whenever the templates are copied.

use std::sync::Arc;

use anyhow::Context;
use blank_db::{Database, WhatsAppBy, WhatsAppTemplate, WhatsAppTemplateGroup};
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::copy::why;
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::meta::{Meta, MetaError},
};

/// How many groups are read at once, and how many templates of each.
const AT_ONCE: u32 = 100;
const FIELDS: &str = "id,name,description,whatsapp_business_templates.limit(1000){id}";

/// The most parts that are read.
const MOST_PARTS: usize = 50;

/// Meta's number and subcode for something that isn't there.
const NOT_THERE: (i64, Option<i64>) = (100, Some(33));

/// A group at Meta with the ids of its templates.
pub(super) struct AtMeta {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) note: String,
    pub(super) templates: Vec<String>,
}

impl AtMeta {
    fn read(said: &Value) -> Option<AtMeta> {
        let text = |name: &str| said[name].as_str().map(str::to_string);
        let templates = said["whatsapp_business_templates"]["data"].as_array();
        let ids = templates.into_iter().flatten();
        Some(AtMeta {
            id: text("id")?,
            name: text("name")?,
            note: text("description").unwrap_or_default(),
            templates: ids
                .filter_map(|template| Some(template["id"].as_str()?.to_string()))
                .collect(),
        })
    }

    fn has(&self, id: &str) -> bool {
        self.templates.iter().any(|one| one == id)
    }
}

/// Every group of the account.
pub(super) async fn all(meta: &Meta<'_>, account: &str) -> Result<Vec<AtMeta>, MetaError> {
    let path = format!("{account}/template_groups");
    let mut with = json!({ "fields": FIELDS, "limit": AT_ONCE });
    let mut groups = Vec::new();
    for _ in 0..MOST_PARTS {
        let said = meta.ask(Method::GET, &path, &with).await?;
        let part = said["data"].as_array().into_iter().flatten();
        groups.extend(part.filter_map(AtMeta::read));
        if said["paging"]["next"].is_null() {
            break;
        }
        with["after"] = said["paging"]["cursors"]["after"].clone();
    }
    Ok(groups)
}

/// Meta's ids of templates, without those it doesn't have.
pub(super) fn ids<'a>(rows: impl IntoIterator<Item = &'a WhatsAppTemplate>) -> Vec<String> {
    let ids = rows.into_iter().filter_map(|row| row.meta_id.clone());
    ids.collect()
}

/// Meta writes ids as numbers where it takes many of them.
fn numbers(ids: &[&String]) -> Value {
    let ids = ids.iter().filter_map(|id| id.parse::<u64>().ok());
    json!(ids.collect::<Vec<u64>>())
}

/// Brings Meta's group in step with Blank's: its name, the templates in it and those that have
/// left it. Gives Meta's id of the group, and none while Meta has none of its templates.
pub(super) async fn tell(
    meta: &Meta<'_>,
    account: &str,
    group: &WhatsAppTemplateGroup,
    inside: &[String],
    left: &[String],
) -> Result<Option<String>, MetaError> {
    let theirs = all(meta, account).await?;
    let same_id = |one: &&AtMeta| group.meta_id.as_deref() == Some(one.id.as_str());
    let here = theirs.iter().find(same_id);
    let here = here.or_else(|| theirs.iter().find(|one| one.name == group.name));
    if here.is_none() && inside.is_empty() {
        return Ok(None);
    }
    // Meta has a template in one group only.
    let mut taken = Vec::new();
    for other in &theirs {
        let out: Vec<&String> = inside.iter().filter(|id| other.has(id)).collect();
        if here.is_some_and(|here| here.id == other.id) || out.is_empty() {
            continue;
        }
        let out = numbers(&out);
        let asked = json!({ "remove_templates": out });
        if let Err(no) = meta.ask(Method::POST, &other.id, &asked).await {
            give_back(meta, taken).await;
            return Err(no);
        }
        taken.push((&other.id, out));
    }
    let told = match here {
        Some(here) => change(meta, here, group, inside, left).await,
        None => make(meta, account, group, inside).await,
    };
    if told.is_err() {
        give_back(meta, taken).await;
    }
    told.map(Some)
}

/// Puts templates back into the groups they were taken from.
async fn give_back(meta: &Meta<'_>, taken: Vec<(&String, Value)>) {
    for (group, templates) in taken {
        let asked = json!({ "add_templates": templates });
        if let Err(no) = meta.ask(Method::POST, group, &asked).await {
            tracing::info!(reason = %why(no), "templates are out of their group at Meta");
        }
    }
}

async fn make(
    meta: &Meta<'_>,
    account: &str,
    group: &WhatsAppTemplateGroup,
    inside: &[String],
) -> Result<String, MetaError> {
    let mut asked = json!({
        "name": group.name,
        "whatsapp_business_templates": numbers(&inside.iter().collect::<Vec<_>>()),
    });
    if !group.note.is_empty() {
        asked["description"] = json!(group.note);
    }
    let path = format!("{account}/template_groups");
    let said = meta.ask(Method::POST, &path, &asked).await?;
    let id = said["id"].as_str().ok_or(MetaError::NoAnswer)?;
    Ok(id.to_string())
}

async fn change(
    meta: &Meta<'_>,
    here: &AtMeta,
    group: &WhatsAppTemplateGroup,
    inside: &[String],
    left: &[String],
) -> Result<String, MetaError> {
    let mut asked = Map::new();
    if here.name != group.name {
        asked.insert("name".to_string(), json!(group.name));
    }
    if here.note != group.note {
        asked.insert("description".to_string(), json!(group.note));
    }
    let new: Vec<&String> = inside.iter().filter(|id| !here.has(id)).collect();
    let gone: Vec<&String> = left.iter().filter(|id| here.has(id)).collect();
    for (name, ids) in [("add_templates", new), ("remove_templates", gone)] {
        if !ids.is_empty() {
            asked.insert(name.to_string(), numbers(&ids));
        }
    }
    if !asked.is_empty() {
        meta.ask(Method::POST, &here.id, &Value::Object(asked))
            .await?;
    }
    Ok(here.id.clone())
}

/// Takes the group away at Meta. One that isn't there any more is fine too.
pub(super) async fn delete(meta: &Meta<'_>, id: &str) -> Result<(), MetaError> {
    match meta.ask(Method::DELETE, id, &json!({})).await {
        Err(MetaError::No(no)) if (no.number, no.sub) == NOT_THERE => Ok(()),
        gone => gone.map(drop),
    }
}

/// Takes over the groups that Meta has. Gives whether anything is another way now.
pub(super) async fn copy(
    shared: &Arc<Shared>,
    db: &Database,
    account: &str,
) -> anyhow::Result<bool> {
    let _alone = shared.whatsapp.grouping.lock().await;
    let meta = Meta::of(shared, account).map_err(why)?;
    let theirs = all(&meta, account).await.map_err(why)?;
    let by = WhatsAppBy::Blank;
    let (mut changed, mut failed) = (false, None);
    // Meta no longer has them, or has them under another name.
    for (group, _) in db.whatsapp_template_groups(by).await? {
        let Some(id) = &group.meta_id else { continue };
        if !theirs.iter().any(|one| one.id == *id) {
            db.change_whatsapp_template_group(by, Some(&group.name), None, Vec::new())
                .await?;
            changed = true;
        }
    }
    for one in theirs {
        let group = WhatsAppTemplateGroup {
            name: one.name,
            note: one.note,
            edited_at: unix_secs() as i64,
            meta_id: Some(one.id),
        };
        // One that has another's old name waits until that one has its new name.
        match db.whatsapp_template_group_came(group, one.templates).await {
            Ok(new) => changed |= new,
            Err(error) => failed = Some(error),
        }
    }
    // A template Meta has got meanwhile may be in a group that it doesn't know.
    for (group, rows) in db.whatsapp_template_groups(by).await? {
        let inside = ids(&rows);
        if group.meta_id.is_none() && !inside.is_empty() {
            keep_in_step(&meta, db, account, &group, &inside).await?;
        }
    }
    match failed {
        Some(error) => Err(error),
        None => Ok(changed),
    }
}

/// Meta has got a template that stands in this group here, so now it can have it there too.
pub(super) async fn joined(shared: &Arc<Shared>, db: &Database, name: &str) {
    let told = async {
        let _alone = shared.whatsapp.grouping.lock().await;
        let account = db.whatsapp_account(WhatsAppBy::Blank).await?;
        let account = account.context("there is no account")?.id;
        let account = account.as_str();
        let meta = Meta::of(shared, account).map_err(why)?;
        let groups = db.whatsapp_template_groups(WhatsAppBy::Blank).await?;
        let found = groups.into_iter().find(|(group, _)| group.name == name);
        let (group, rows) = found.context("the group is gone")?;
        keep_in_step(&meta, db, account, &group, &ids(&rows)).await
    };
    if let Err(error) = told.await {
        tracing::info!(reason = %format!("{error:#}"), "Meta didn't take a template into its group");
    }
}

async fn keep_in_step(
    meta: &Meta<'_>,
    db: &Database,
    account: &str,
    group: &WhatsAppTemplateGroup,
    inside: &[String],
) -> anyhow::Result<()> {
    let id = tell(meta, account, group, inside, &[]).await.map_err(why)?;
    if id != group.meta_id {
        let keep = move |group: &mut WhatsAppTemplateGroup| group.meta_id = id;
        db.change_whatsapp_row(WhatsAppBy::Blank, &[&group.name], keep)
            .await?;
    }
    Ok(())
}
