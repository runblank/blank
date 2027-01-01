//! Blank's copy of the flows at Meta. Somebody can also make or change one there, so they are
//! read again when somebody opens the flows, and whenever Meta tells something about one.

use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
};

use anyhow::Context;
use blank_db::{Database, Stored, WhatsAppBy, WhatsAppFlow};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{Flow, FlowAtMeta, FlowInside, FlowNews, FlowSaid, FlowStands};
use reqwest::Method;
use serde_json::{Value, json};

use super::{flow, now, pictures, screens};
use crate::{
    shared::Shared,
    whatsapp::{
        meta::{Meta, MetaError},
        news,
        templates::copy::why,
    },
};

/// How many flows are read at once, and the most parts of the list that are read.
const AT_ONCE: u32 = 100;
const MOST_PARTS: usize = 20;

/// How long a copy is good enough while Meta tells what changes, in seconds.
const FRESH: i64 = 5 * 60;

/// The most bytes that Meta's JSON of one flow can have.
const MOST_BYTES: usize = 10 * 1024 * 1024;

/// Meta's number and subcode for something that isn't there.
const NOT_THERE: (i64, Option<i64>) = (100, Some(33));

/// When the flows were last read.
#[derive(Default)]
pub(in crate::whatsapp) struct Looked(AtomicI64);

/// Somebody looks at the flows. They are read again unless that was done just now.
pub(in crate::whatsapp) fn opened(shared: &Arc<Shared>) {
    let (last, now) = (&shared.whatsapp.flows.0, now());
    let before = last.load(Ordering::Relaxed);
    let again = now >= before + FRESH;
    // Two windows that open at once ask once.
    let first = || last.compare_exchange(before, now, Ordering::Relaxed, Ordering::Relaxed);
    if !again || first().is_err() {
        return;
    }
    let shared = shared.clone();
    tokio::spawn(async move {
        if let Err(error) = all(&shared).await {
            shared.whatsapp.flows.0.store(before, Ordering::Relaxed);
            tracing::info!(reason = %format!("{error:#}"), "the flows were not copied");
        }
    });
}

/// Reads every flow of the account.
pub(in crate::whatsapp) async fn all(shared: &Arc<Shared>) -> anyhow::Result<()> {
    let db = shared.database().context("the workspace is not open")?;
    let Some(account) = db.whatsapp_account(WhatsAppBy::Blank).await? else {
        return Ok(());
    };
    let meta = Meta::of(shared, &account.id).map_err(why)?;
    let known = db.whatsapp_flow_names().await?;
    let found = list(&meta, &account.id).await.map_err(why)?;
    let there: HashSet<&String> = found.iter().map(|flow| &flow.id).collect();
    let gone: Vec<String> = known
        .into_iter()
        .filter(|(id, _)| !there.contains(id))
        .map(|(_, name)| name)
        .collect();
    let mut changed = false;
    for name in gone {
        changed |= not_at_meta(&db, &name).await?;
    }
    for flow in found {
        changed |= take_in(shared, &db, &meta, flow, false).await?;
    }
    if changed {
        news::changed(shared, &[Part::Flows, Part::Standing], None);
    }
    Ok(())
}

/// The flows that Meta has for an account.
pub(super) async fn list(meta: &Meta<'_>, account: &str) -> Result<Vec<FlowAtMeta>, MetaError> {
    let path = format!("{account}/flows");
    let mut with = json!({ "fields": FlowAtMeta::FIELDS, "limit": AT_ONCE });
    let mut all = Vec::new();
    for _ in 0..MOST_PARTS {
        let said = meta.ask(Method::GET, &path, &with).await?;
        let part = said["data"].as_array().ok_or(MetaError::NoAnswer)?;
        all.extend(part.iter().filter_map(FlowAtMeta::read));
        if said["paging"]["next"].is_null() {
            return Ok(all);
        }
        with["after"] = said["paging"]["cursors"]["after"].clone();
    }
    // Without the rest of it, what it doesn't name would look as if it were gone.
    Err(MetaError::NoAnswer)
}

/// One flow as Meta has it, or nothing when it has none with this id.
pub(super) async fn at_meta(meta: &Meta<'_>, id: &str) -> Result<Option<FlowAtMeta>, MetaError> {
    let with = json!({ "fields": FlowAtMeta::FIELDS });
    match meta.ask(Method::GET, id, &with).await {
        Ok(said) => Ok(FlowAtMeta::read(&said)),
        Err(MetaError::No(no)) if (no.number, no.sub) == NOT_THERE => Ok(None),
        Err(why) => Err(why),
    }
}

/// What is in a flow at Meta.
async fn inside(shared: &Shared, meta: &Meta<'_>, id: &str) -> anyhow::Result<Option<FlowInside>> {
    let path = format!("{id}/assets");
    let said = meta.ask(Method::GET, &path, &Value::Null).await;
    let said = said.map_err(why)?;
    let files = said["data"].as_array().into_iter().flatten();
    let address = files
        .filter(|file| file["asset_type"] == "FLOW_JSON")
        .find_map(|file| file["download_url"].as_str());
    let Some(address) = address else {
        return Ok(None);
    };
    let bytes = shared.whatsapp.meta.fetch(address, MOST_BYTES).await;
    let bytes = bytes.context("Meta did not give what is in a flow")?;
    Ok(serde_json::from_slice(&bytes)
        .ok()
        .and_then(|json| FlowInside::read(&json)))
}

/// Takes in what Meta tells about a flow. Meta is asked how it stands now, which is right also
/// when this comes late or twice.
pub(in crate::whatsapp) async fn hear(shared: &Arc<Shared>, said: FlowNews) -> anyhow::Result<()> {
    let db = shared.database().context("the workspace is not open")?;
    let meta = match Meta::of(shared, &said.account) {
        Ok(meta) => meta,
        // Without the key nobody can ask, now or later.
        Err(MetaError::NoKey) => return Ok(()),
        Err(error) => return Err(why(error)),
    };
    let by = WhatsAppBy::Blank;
    let known = async || db.whatsapp_row_of_meta::<WhatsAppFlow>(by, &said.id).await;
    let mut changed = match at_meta(&meta, &said.id).await.map_err(why)? {
        Some(flow) => {
            // It can have been changed there and published again.
            let moved = matches!(said.said, FlowSaid::Stands(_));
            take_in(shared, &db, &meta, flow, moved).await?
        }
        None => match known().await? {
            Some(row) => not_at_meta(&db, &row.name).await?,
            None => false,
        },
    };
    if let (Some(row), FlowSaid::Warns | FlowSaid::FineAgain) = (known().await?, said.said) {
        let words = said.words.filter(|_| said.said == FlowSaid::Warns);
        changed |= row.why != words;
        let change = move |row: &mut WhatsAppFlow| row.why = words;
        db.change_whatsapp_row(by, &[&row.name], change).await?;
    }
    if changed {
        news::changed(shared, &[Part::Flows, Part::Standing], None);
    }
    Ok(())
}

/// A flow that Meta doesn't have any more, or not for this account, is a draft again.
async fn not_at_meta(db: &Database, name: &str) -> anyhow::Result<bool> {
    let change = |row: &mut WhatsAppFlow| {
        (row.meta_id, row.state_at_meta, row.why) = (None, None, None);
        row.state = FlowStands::Draft.name().to_string();
        row.state_at = now();
    };
    let changed = db.change_whatsapp_row(WhatsAppBy::Blank, &[name], change);
    Ok(changed.await?.is_some())
}

/// Takes in one flow as Meta has it, and what is in it when that can be different. Gives
/// whether something is different now.
async fn take_in(
    shared: &Shared,
    db: &Database,
    meta: &Meta<'_>,
    found: FlowAtMeta,
    moved: bool,
) -> anyhow::Result<bool> {
    let by = WhatsAppBy::Blank;
    let mut row = db
        .whatsapp_row_of_meta::<WhatsAppFlow>(by, &found.id)
        .await?;
    if row.is_none() {
        // Meta can tell that a flow was made before it answers who made it.
        let same = db.whatsapp_flow_named(by, &found.name).await?;
        row = same.filter(|row| row.meta_id.is_none());
    }
    let changed_there = |row: &WhatsAppFlow| {
        let moved = moved || row.state != found.stands.name();
        let unknown = row.asked.is_empty() && found.stands != FlowStands::Draft;
        unknown || moved && found.stands == FlowStands::Published && !row.edited_here
    };
    let read = match row.as_ref().is_none_or(changed_there) {
        true => inside(shared, meta, &found.id).await?,
        false => None,
    };
    let Some(before) = row else {
        let mut row = new_row(db, &found).await?;
        if let Some(mut inside) = read {
            inside.more |= !pictures::take_in(shared, &mut inside.screens);
            put_in(&mut row, inside);
        }
        db.add_whatsapp_row(by, row).await?;
        return Ok(true);
    };
    let read = read.map(|mut inside| {
        inside.keep_columns(&screens(&before));
        // The same flow keeps its own pictures.
        let same = before.edited_here || asks_the_same(&flow(&before), &inside);
        let all_here = same || pictures::take_in(shared, &mut inside.screens);
        inside.more |= !all_here;
        (inside, same)
    });
    let change = move |row: &mut WhatsAppFlow| {
        row.meta_id = Some(found.id);
        match read {
            Some((inside, true)) => add_asked(row, &inside),
            Some((inside, false)) => put_in(row, inside),
            None => {}
        }
        stands(row, found.stands);
    };
    let key = [before.name.as_str()];
    let after = db.change_whatsapp_row(by, &key, change).await?;
    Ok(after.is_some_and(|after| after != before))
}

/// A row for a flow that was made somewhere else.
async fn new_row(db: &Database, found: &FlowAtMeta) -> anyhow::Result<WhatsAppFlow> {
    let mut name = found.name.clone();
    for number in 2.. {
        let taken = db.whatsapp_flow_named(WhatsAppBy::Blank, &name).await?;
        if taken.is_none() {
            break;
        }
        name = format!("{} {number}", found.name);
    }
    let mut made = Flow {
        name,
        ..Flow::default()
    };
    made.settle();
    let mut row = WhatsAppFlow {
        name: made.name,
        text: made.text,
        button: made.label,
        meta_id: Some(found.id.clone()),
        edited_at: now(),
        state_at: now(),
        ..WhatsAppFlow::default()
    };
    stands(&mut row, found.stands);
    Ok(row)
}

/// Whether both ask for the same in the same order, so that what Blank has is what Meta has.
fn asks_the_same(here: &Flow, there: &FlowInside) -> bool {
    let here = here.screens.iter().map(|screen| &screen.parts);
    let there = there.screens.iter().map(|screen| &screen.parts);
    here.len() == there.len()
        && here.zip(there).all(|(here, there)| {
            here.len() == there.len()
                && here.iter().zip(there).all(|(here, there)| {
                    let picture = here.kind == blank_whatsapp::FlowPartKind::Image;
                    let words = here.ask.trim() == there.ask.trim();
                    here.kind == there.kind && (picture || words) && here.options == there.options
                })
        })
}

/// Adds what Blank didn't know yet of what the flow asks.
fn add_asked(row: &mut WhatsAppFlow, inside: &FlowInside) {
    for (name, asked) in &inside.asked {
        let known = row.asked.entry(name.clone());
        known.or_insert_with(|| json!(asked));
    }
}

/// Takes over what is in the flow at Meta.
fn put_in(row: &mut WhatsAppFlow, inside: FlowInside) {
    let asked = inside.asked.iter();
    let asked = asked.map(|(name, asked)| (name.clone(), json!(asked)));
    row.asked.extend(asked);
    let screens = inside.screens.iter().map(|screen| json!(screen));
    row.screens = Stored(screens.collect());
    row.fixed = inside.more;
    row.edited_at = now();
}

/// Keeps how a flow stands at Meta. Here it stays a draft as long as it was changed and not
/// published again.
fn stands(row: &mut WhatsAppFlow, at_meta: FlowStands) {
    let before = row.state_at_meta.as_deref().map(FlowStands::of);
    // Somebody changes it at Meta, and what is out goes on.
    if at_meta == FlowStands::Draft && before.is_some_and(|before| before != FlowStands::Draft) {
        return;
    }
    row.state_at_meta = Some(at_meta.name().to_string());
    let goes_out = matches!(at_meta, FlowStands::Published | FlowStands::SlowedDown);
    if goes_out && row.edited_here || row.state == at_meta.name() {
        return;
    }
    row.state = at_meta.name().to_string();
    row.state_at = now();
    if at_meta == FlowStands::Published {
        row.why = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_that_waits_here_stays_a_draft() {
        let mut row = WhatsAppFlow {
            state: "draft".to_string(),
            state_at_meta: Some("published".to_string()),
            edited_here: true,
            ..WhatsAppFlow::default()
        };
        stands(&mut row, FlowStands::SlowedDown);
        assert_eq!(
            (&*row.state, row.state_at_meta.as_deref()),
            ("draft", Some("slowed down"))
        );
        stands(&mut row, FlowStands::Stopped);
        assert_eq!(row.state, "stopped");

        row.edited_here = false;
        stands(&mut row, FlowStands::Published);
        assert_eq!(row.state, "published");
        // Meta calls it a draft as soon as somebody changes it there.
        stands(&mut row, FlowStands::Draft);
        assert_eq!(
            (&*row.state, row.state_at_meta.as_deref()),
            ("published", Some("published"))
        );
    }
}
