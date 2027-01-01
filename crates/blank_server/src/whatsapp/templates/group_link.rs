//! The template that carries the link to a group, which Meta wrote.

use std::sync::Arc;

use anyhow::Context;
use blank_db::Database;
use blank_whatsapp::{ReadyAtMeta, TAKES_GROUP, TemplateAtMeta};

use super::library;
use crate::shared::Shared;

/// The language it is sent in.
const SENT_IN: &str = "en_US";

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
