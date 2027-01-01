//! Meta's library of ready templates. It is read whole for a language and kept for a day,
//! because Meta itself looks only for one word at a time.

use std::sync::Arc;

use blank_db::{Database, WhatsAppBy};
use blank_whatsapp::{FindReadyTemplate, ReadyAtMeta, Refusal, best_ready, rules};
use reqwest::Method;
use serde_json::json;
use tokio::sync::Mutex;

use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        functions::{Answer, Came, Step, Work, broke, nothing_stops},
        meta::{Meta, MetaError},
    },
};

/// How long a language that was read is good enough, in seconds, and how many are kept.
const FRESH: i64 = 24 * 60 * 60;
const MOST_LANGUAGES: usize = 4;

/// How many templates are read at once, and the most parts that are read.
const AT_ONCE: u32 = 200;
const MOST_PARTS: usize = 50;

/// The language the library is shown in. Every template of it has this one.
const SHOWN_IN: &str = "en_US";

/// How many templates an agent gets for its words.
const MOST_FOUND: usize = 10;

/// What was read of the library, the language that was used last at the end.
#[derive(Default)]
pub(in crate::whatsapp) struct Library(Mutex<Vec<Read>>);

struct Read {
    language: String,
    at: i64,
    ready: Arc<[ReadyAtMeta]>,
}

/// Every ready template in the language with this code.
pub(super) async fn all(
    shared: &Arc<Shared>,
    db: &Database,
    language: &str,
) -> Result<Arc<[ReadyAtMeta]>, Vec<Refusal>> {
    let now = unix_secs() as i64;
    // Who comes meanwhile waits for the same answer.
    let mut kept = shared.whatsapp.library.0.lock().await;
    kept.retain(|read| now - read.at < FRESH);
    let read = match kept.iter().position(|read| read.language == language) {
        Some(place) => kept.remove(place),
        None => {
            let account = db.whatsapp_account(WhatsAppBy::Blank).await;
            let account = account.map_err(broke)?;
            let ready = match account {
                Some(account) => ask(shared, &account.id, language).await,
                None => Err(MetaError::NoKey),
            };
            Read {
                language: language.to_string(),
                at: now,
                ready: ready.map_err(|no| vec![no.refusal()])?,
            }
        }
    };
    let ready = read.ready.clone();
    kept.push(read);
    let over = kept.len().saturating_sub(MOST_LANGUAGES);
    kept.drain(..over);
    Ok(ready)
}

async fn ask(
    shared: &Shared,
    account: &str,
    language: &str,
) -> Result<Arc<[ReadyAtMeta]>, MetaError> {
    let meta = Meta::of(shared, account)?;
    let mut with = json!({ "language": language, "limit": AT_ONCE });
    let mut ready = Vec::new();
    for _ in 0..MOST_PARTS {
        let path = "message_template_library";
        let said = meta.ask(Method::GET, path, &with).await?;
        let part = said["data"].as_array().ok_or(MetaError::NoAnswer)?;
        ready.extend(part.iter().filter_map(ReadyAtMeta::read));
        if said["paging"]["next"].is_null() {
            break;
        }
        with["after"] = said["paging"]["cursors"]["after"].clone();
    }
    ready.sort_by(|one: &ReadyAtMeta, other| one.template.name.cmp(&other.template.name));
    Ok(ready.into())
}

pub(in crate::whatsapp) async fn find_ready_template(
    work: &Work,
    with: FindReadyTemplate,
    step: Step,
) -> Answer<FindReadyTemplate> {
    let mut wrong = Vec::new();
    if with.words.trim().is_empty() && with.topic.is_none() {
        wrong.push(Refusal::empty("words", rules::EMPTY));
    }
    let warned = nothing_stops(wrong)?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }
    let all = all(&work.shared, &work.db, SHOWN_IN).await?;
    let found = best_ready(&all, &with.words, with.topic.as_deref(), MOST_FOUND);
    Ok((Came::Done(found), warned))
}
