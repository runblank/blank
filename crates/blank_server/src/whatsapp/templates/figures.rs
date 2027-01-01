//! How often each template was sent, read and tapped. Blank counts its own messages, and Meta
//! also those of other programs.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::Context;
use blank_db::{Database, WhatsAppBy, WhatsAppTemplateAtMeta, WhatsAppTemplateDay};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{Category, TemplateDayAtMeta};
use jiff::Timestamp;
use reqwest::Method;
use serde_json::{Value, json};

use super::copy::why;
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        meta::{Meta, MetaError},
        news, offers,
    },
};

const DAY: i64 = 24 * 60 * 60;

/// How long a count is good enough, in seconds: of Blank's own messages, and of Meta's.
const OWN_FRESH: i64 = 60;
const META_FRESH: i64 = 6 * 60 * 60;

/// How many days back Blank counts its own messages, because a message can be read late.
const OWN_DAYS: i64 = 30;

/// How many days Meta keeps, and how many are asked for once more because they can still grow.
const META_DAYS: i64 = 89;
const AGAIN_DAYS: i64 = 3;

/// How many templates Meta counts at once.
const AT_ONCE: usize = 10;

/// Meta's number for an account that hasn't asked for these figures yet.
const NOT_SWITCHED_ON: i64 = 200;

/// What Meta calls the way that offers go.
const OFFERS: &str = "MARKETING_MESSAGES_LITE_API";

/// How the counting goes.
#[derive(Default)]
pub(in crate::whatsapp) struct Counting {
    runs: AtomicBool,
    /// When Blank's own messages were last counted, and when Meta was last asked.
    last: Mutex<(i64, i64)>,
}

/// Somebody looks at the templates. They are counted again unless that was done just now.
pub(in crate::whatsapp) fn opened(shared: &Arc<Shared>) {
    let counting = &shared.whatsapp.counting;
    let now = unix_secs() as i64;
    let (own, at_meta) = *counting.last.lock().unwrap_or_else(PoisonError::into_inner);
    if now < own + OWN_FRESH || counting.runs.swap(true, Ordering::AcqRel) {
        return;
    }
    let ask = now >= at_meta + META_FRESH;
    let shared = shared.clone();
    tokio::spawn(async move {
        let counted = count(&shared, now, ask).await;
        if let Err(error) = &counted {
            tracing::info!(reason = %format!("{error:#}"), "the templates were not counted");
        }
        let counting = &shared.whatsapp.counting;
        // While the first copy runs, most templates are still missing.
        if !matches!(counted, Ok(false)) {
            let mut last = counting.last.lock().unwrap_or_else(PoisonError::into_inner);
            last.0 = now;
            if ask && counted.is_ok() {
                last.1 = now;
            }
        }
        counting.runs.store(false, Ordering::Release);
    });
}

/// Counts, and gives false as long as the templates aren't here.
async fn count(shared: &Arc<Shared>, now: i64, ask: bool) -> anyhow::Result<bool> {
    let db = shared.database().context("the workspace is not open")?;
    let account = db.whatsapp_account(WhatsAppBy::Blank).await?;
    let Some(account) = account.filter(|account| account.templates_copied_at.is_some()) else {
        return Ok(false);
    };
    if db.whatsapp_count_templates(now - OWN_DAYS * DAY).await? {
        news::changed(shared, &[Part::Templates], None);
    }
    if ask {
        let days = at_meta(shared, &db, &account.id, account.currency.clone(), now).await?;
        let new = db.whatsapp_template_days_came(days).await?;
        if offers::count_offers(shared, &db, &account, now).await? || new {
            news::changed(shared, &[Part::Templates], None);
        }
    }
    if offers::count_campaigns(&db, &account, now).await? {
        news::changed(shared, &[Part::Campaigns], None);
    }
    Ok(true)
}

/// Every day that Meta counted since the last time.
async fn at_meta(
    shared: &Shared,
    db: &Database,
    account: &str,
    currency: Option<String>,
    now: i64,
) -> anyhow::Result<Vec<WhatsAppTemplateDay>> {
    let (templates, last) = db.whatsapp_templates_to_count().await?;
    let first = now - META_DAYS * DAY;
    let since = last.map_or(first, |last| (last - AGAIN_DAYS * DAY).max(first));
    let since = since.div_euclid(DAY) * DAY;
    let meta = Meta::of(shared, account).map_err(why)?;
    let asking = Asking {
        meta,
        path: format!("{account}/template_analytics"),
        account,
        span: (since, now),
    };
    let mut days: HashMap<(String, i64), TemplateDayAtMeta> = HashMap::new();
    let offer =
        |template: &&WhatsAppTemplateAtMeta| template.category == Category::Marketing.name();
    let offers: Vec<_> = templates.iter().filter(offer).collect();
    let all: Vec<_> = templates.iter().collect();
    // Offers go out on a way of their own, and Meta counts that by itself.
    for (templates, of_offers) in [(all, false), (offers, true)] {
        for some in templates.chunks(AT_ONCE) {
            for day in asking.days(some, of_offers).await.map_err(why)? {
                let key = (day.id.clone(), day.day);
                let sum = days.entry(key).or_default();
                sum.sent += day.sent;
                sum.delivered += day.delivered;
                sum.read += day.read;
                sum.tapped += day.tapped;
                sum.cost += day.cost;
            }
        }
    }
    let named: HashMap<&str, &WhatsAppTemplateAtMeta> = templates
        .iter()
        .map(|template| (template.meta_id.as_str(), template))
        .collect();
    let rows = days.into_iter().filter_map(|((id, at), day)| {
        let template = named.get(id.as_str())?;
        Some(WhatsAppTemplateDay {
            template: template.name.clone(),
            language: template.language.clone(),
            day: Timestamp::from_second(at).ok()?.strftime("%F").to_string(),
            sent: day.sent,
            delivered: day.delivered,
            read: day.read,
            tapped: day.tapped,
            cost: day.cost,
            currency: currency.clone(),
            ..WhatsAppTemplateDay::default()
        })
    });
    Ok(rows.collect())
}

struct Asking<'a> {
    meta: Meta<'a>,
    path: String,
    account: &'a str,
    span: (i64, i64),
}

impl Asking<'_> {
    async fn days(
        &self,
        templates: &[&WhatsAppTemplateAtMeta],
        of_offers: bool,
    ) -> Result<Vec<TemplateDayAtMeta>, MetaError> {
        let ids: Vec<&str> = templates.iter().map(|one| one.meta_id.as_str()).collect();
        let mut with = json!({
            "start": self.span.0,
            "end": self.span.1,
            "granularity": "DAILY",
            "metric_types": TemplateDayAtMeta::METRICS,
            "template_ids": ids,
        });
        if of_offers {
            with["product_type"] = OFFERS.into();
        }
        let said = match self.meta.ask(Method::GET, &self.path, &with).await {
            Err(MetaError::No(no)) if no.number == NOT_SWITCHED_ON => {
                self.switch_on().await?;
                self.meta.ask(Method::GET, &self.path, &with).await?
            }
            said => said?,
        };
        Ok(TemplateDayAtMeta::read_all(&said))
    }

    /// Meta counts only for an account that wants it.
    async fn switch_on(&self) -> Result<Value, MetaError> {
        let with = json!({ "is_enabled_for_insights": true });
        self.meta.ask(Method::POST, self.account, &with).await
    }
}

/// What Meta counted and charged by day for a template whose people it chose. It counts these
/// apart from the other offers, and gives nothing when it is asked for offers.
pub(in crate::whatsapp) async fn of_chosen(
    meta: &Meta<'_>,
    account: &str,
    id: &str,
    (since, until): (i64, i64),
) -> Result<Vec<TemplateDayAtMeta>, MetaError> {
    let mut with = json!({
        "start": since,
        "end": until,
        "granularity": "DAILY",
        "metric_types": TemplateDayAtMeta::METRICS,
        "template_ids": [id],
    });
    let path = format!("{account}/template_analytics");
    let mut days = Vec::new();
    loop {
        let said = meta.ask(Method::GET, &path, &with).await?;
        let more = TemplateDayAtMeta::read_all(&said);
        // A page with nothing on it would bring itself again.
        if said["paging"]["next"].is_null() || more.is_empty() {
            days.extend(more);
            return Ok(days);
        }
        days.extend(more);
        with["after"] = said["paging"]["cursors"]["after"].clone();
    }
}
