//! The template that carries the link to a group. Meta wrote it, and Blank sends it in by itself
//! for a business that can have groups: without it nobody gets the link who didn't write in the
//! last 24 hours.

use std::sync::Arc;

use anyhow::Context;
use blank_db::{Database, WhatsAppBy, WhatsAppTemplate};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{ReadyAtMeta, TAKES_GROUP, TemplateAtMeta, TemplateIds, TemplateState};
use reqwest::Method;

use super::{copy::why, library, row, submit::NAME_IN_USE};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        groups::can_have,
        meta::{Meta, MetaError},
        news,
    },
};

/// The language it is sent in.
const SENT_IN: &str = "en_US";

/// Meta's subcode for a name whose template was deleted not long ago.
const JUST_DELETED: i64 = 2_388_023;

/// How many names are tried when others have it already.
const MOST_NAMES: usize = 5;

/// The templates of Meta's library that carry the link to a group.
async fn ready(shared: &Arc<Shared>, db: &Database) -> anyhow::Result<Vec<ReadyAtMeta>> {
    let all = library::all(shared, db, SENT_IN).await;
    let all = all.ok().context("the library was not read")?;
    let carries = |ready: &&ReadyAtMeta| {
        let takes = &ready.template.ready_types;
        takes.values().any(|takes| takes == TAKES_GROUP)
    };
    Ok(all.iter().filter(carries).cloned().collect())
}

/// Meta lists its own templates without what their variables take. Here it is filled in for the
/// ones that carry the link to a group.
pub(super) async fn fill_in(shared: &Arc<Shared>, db: &Database, found: &mut [TemplateAtMeta]) {
    let from_library = |one: &&mut TemplateAtMeta| one.template.ready.is_some();
    let mut found = found.iter_mut().filter(from_library).peekable();
    if found.peek().is_none() {
        return;
    }
    // Without the library the next copy does it.
    let ready = ready(shared, db).await.unwrap_or_default();
    for one in found {
        let is = |ready: &&ReadyAtMeta| ready.template.ready == one.template.ready;
        if let Some(ready) = ready.iter().find(is) {
            one.template.ready_types = ready.template.ready_types.clone();
        }
    }
}

/// Sends it in when a number can have groups and the account has none yet.
pub(super) async fn have(shared: &Arc<Shared>, db: &Database, account: &str) -> anyhow::Result<()> {
    let by = WhatsAppBy::Blank;
    let numbers = db.whatsapp_numbers(by).await?;
    let wanted = numbers
        .iter()
        .any(|number| can_have(number) && number.account_id.as_deref() == Some(account));
    if !wanted
        || db
            .whatsapp_template_taking(by, TAKES_GROUP)
            .await?
            .is_some()
    {
        return Ok(());
    }
    let ready = ready(shared, db).await?;
    let mut template = ready.into_iter().next().context("there is none")?.template;
    let (meta, name) = (
        Meta::of(shared, account).map_err(why)?,
        template.name.clone(),
    );
    for place in 1..=MOST_NAMES {
        if place > 1 {
            template.name = format!("{name}_{place}");
        }
        let key = [template.name.as_str(), template.language.as_str()];
        if db
            .whatsapp_row::<WhatsAppTemplate>(by, &key)
            .await?
            .is_some()
        {
            continue;
        }
        let whole = template.for_ready(&TemplateIds::default());
        let whole = whole.context("it is not one of Meta's")?;
        let at = unix_secs() as i64;
        let path = format!("{account}/message_templates");
        let said = match meta.ask(Method::POST, &path, &whole).await {
            Err(MetaError::No(no)) if matches!(no.sub, Some(NAME_IN_USE | JUST_DELETED)) => {
                continue;
            }
            // When Meta has it all the same, the next copy brings it.
            said => said.map_err(why)?,
        };
        let mut row = row::draft(&template, at);
        let state = said["status"].as_str().and_then(TemplateState::read);
        row::stands(&mut row, state.unwrap_or(TemplateState::InReview), at);
        row.meta_id = said["id"].as_str().map(str::to_string);
        // Meta's news about it may have brought it here already.
        let came = db.whatsapp_templates_came(vec![row], |here, came| {
            here.content = came.content;
        });
        came.await?;
        news::changed(shared, &[Part::Templates, Part::Groups], None);
        return Ok(());
    }
    anyhow::bail!("every name is in use")
}
