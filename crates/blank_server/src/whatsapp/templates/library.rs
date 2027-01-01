//! Meta's library of ready templates. It is read whole for a language and kept for a day,
//! because Meta itself looks only for one word at a time.

use std::{collections::BTreeMap, slice, sync::Arc};

use blank_core::{ListQuery, ValueCount};
use blank_db::{Database, WhatsAppBy};
use blank_protocol::{
    Failure, Values, code,
    whatsapp::{ListOf, Listed, MOST_ROWS, ReadyTemplate, ValuesOf},
};
use blank_whatsapp::{
    FindReadyTemplate, ReadyAtMeta, Refusal, Template, best_ready, language_code, rules,
};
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

/// The ready template with this name, in the language with this name.
pub(super) async fn named(
    work: &Work,
    name: &str,
    language: &str,
) -> Result<Option<ReadyAtMeta>, Vec<Refusal>> {
    let code = language_code(language).unwrap_or(language);
    let all = all(&work.shared, &work.db, code).await?;
    let ready = all.iter().find(|ready| ready.template.name == name);
    Ok(ready.cloned())
}

/// The ready template that this one still is, word for word.
pub(super) async fn still(
    work: &Work,
    template: &Template,
) -> Result<Option<ReadyAtMeta>, Vec<Refusal>> {
    let Some(name) = &template.ready else {
        return Ok(None);
    };
    let ready = named(work, name, &template.language).await?;
    Ok(ready.filter(|ready| ready.is_unchanged(template)))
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

/// A part of the library as the screen shows it.
pub(in crate::whatsapp) async fn list(
    shared: &Arc<Shared>,
    db: &Database,
    asked: ListOf,
) -> Result<Listed<ReadyTemplate>, Failure> {
    let all = all(shared, db, SHOWN_IN).await.map_err(failed)?;
    let mut left: Vec<&ReadyAtMeta> = left(&all, &asked.find, None).collect();
    if let Some(sort) = &asked.find.sort {
        left.sort_by_key(|ready| match column(ready, &sort.column).first() {
            Some(value) => value.as_str(),
            None => &ready.template.name,
        });
        if sort.descending {
            left.reverse();
        }
    }
    let from = usize::try_from(asked.from).unwrap_or(usize::MAX);
    let rows = left.iter().skip(from);
    Ok(Listed {
        rows: rows
            .take(asked.count.min(MOST_ROWS) as usize)
            .map(|ready| ReadyTemplate {
                template: ready.template.clone(),
                topic: ready.topic.clone(),
                use_case: ready.use_case.clone(),
                industries: ready.industries.clone(),
            })
            .collect(),
        from: asked.from,
        total: left.len() as u64,
        all: all.len() as u64,
    })
}

/// The values one column of the library holds, the most frequent first.
pub(in crate::whatsapp) async fn values(
    shared: &Arc<Shared>,
    db: &Database,
    asked: ValuesOf,
) -> Result<Values, Failure> {
    let all = all(shared, db, SHOWN_IN).await.map_err(failed)?;
    let mut counted = BTreeMap::new();
    for ready in left(&all, &asked.find, Some(&asked.column)) {
        for value in column(ready, &asked.column) {
            *counted.entry(value).or_insert(0) += 1;
        }
    }
    let counted = counted.into_iter().map(|(value, count)| ValueCount {
        value: value.clone(),
        count,
    });
    let mut values: Vec<ValueCount> = counted.collect();
    values.sort_by_key(|value| std::cmp::Reverse(value.count));
    Ok(Values {
        more: false,
        values,
    })
}

/// What the search and the filters leave, without the filter of one column.
fn left<'a>(
    all: &'a [ReadyAtMeta],
    find: &'a ListQuery,
    without: Option<&'a str>,
) -> impl Iterator<Item = &'a ReadyAtMeta> {
    let search = find.search.as_deref().unwrap_or_default().to_lowercase();
    let filters = find.filters.iter();
    let filters: Vec<_> = filters
        .filter(|filter| !filter.keep.is_empty() && Some(filter.column.as_str()) != without)
        .collect();
    all.iter().filter(move |ready| {
        let (name, body) = (&ready.template.name, &ready.template.body);
        let text = format!(
            "{name} {} {} {body}",
            name.replace('_', " "),
            ready.use_case
        );
        let text = text.to_lowercase();
        search.split_whitespace().all(|word| text.contains(word))
            && filters.iter().all(|filter| {
                let values = column(ready, &filter.column);
                values.iter().any(|value| filter.keep.contains(value))
            })
    })
}

/// What a template of the library holds in one column.
fn column<'a>(ready: &'a ReadyAtMeta, column: &str) -> &'a [String] {
    match column {
        "name" => slice::from_ref(&ready.template.name),
        "topic" => slice::from_ref(&ready.topic),
        "use_case" => slice::from_ref(&ready.use_case),
        "industries" => &ready.industries,
        _ => &[],
    }
}

fn failed(why: Vec<Refusal>) -> Failure {
    let why = why.into_iter().next().unwrap_or_default();
    Failure::new(code::FAILED, why.why)
}
