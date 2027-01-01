//! Groups of templates as Meta has them. Blank's own groups are brought in step with them
//! whenever the templates are copied.

use std::sync::Arc;

use blank_db::{Database, WhatsAppBy, WhatsAppTemplateGroup};
use reqwest::Method;
use serde_json::{Value, json};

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
    match failed {
        Some(error) => Err(error),
        None => Ok(changed),
    }
}
