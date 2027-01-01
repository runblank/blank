//! What Meta counts of offers beside the messages: what people did on the website afterwards, and
//! how many messages of similar businesses are read and tapped. And what a campaign brought of
//! all that.

use std::collections::HashMap;

use blank_db::{
    Database, Stored, StoredObject, WhatsAppAccount, WhatsAppBy, WhatsAppCampaign,
    WhatsAppTemplate, WhatsAppTemplateAtMeta, WhatsAppTemplateDay,
};
use blank_protocol::whatsapp::{Compared, OnWebsite};
use blank_whatsapp::{OthersReach, WebsiteDay};
use jiff::Timestamp;
use reqwest::Method;
use serde::Serialize;
use serde_json::{Value, json};

use super::{WEBSITE, kept};
use crate::{
    shared::Shared,
    whatsapp::{
        meta::{Meta, MetaError},
        reading::cost,
    },
};

const DAY: i64 = 24 * 60 * 60;

/// How many days back Meta is asked, because somebody can buy long after the message.
const BACK: i64 = 30;

/// More days than a campaign runs, or than Meta is asked for.
const MOST_DAYS: u32 = 400;

/// Of how many offers, the last used first.
const MOST: usize = 50;

/// How many templates are read at once to learn where Meta counts them, and how many parts.
const AT_ONCE: usize = 500;
const MOST_PARTS: usize = 20;

/// How many days back a campaign can still bring something.
const CAMPAIGN_DAYS: i64 = 90;

/// Asks Meta and keeps what it says. Gives whether anything is new. A business that doesn't let
/// Blank read this has none of it, and that is no error.
pub(in crate::whatsapp) async fn count_offers(
    shared: &Shared,
    db: &Database,
    account: &WhatsAppAccount,
    now: i64,
) -> anyhow::Result<bool> {
    let since = now - BACK * DAY;
    let mut offers = db.whatsapp_offers_used(since).await?;
    offers.truncate(MOST);
    let Ok(meta) = Meta::of(shared, &account.id) else {
        return Ok(false);
    };
    if offers.is_empty() {
        return Ok(false);
    }
    let counted = Counted::new(meta, account, (since, now)).await;
    let Ok(counted) = counted else {
        return Ok(false);
    };
    let (mut days, mut new) = (Vec::new(), false);
    for offer in &offers {
        match counted.others(offer).await {
            Ok(Some(others)) => new |= keep_compared(db, offer, others).await?,
            Ok(None) => {}
            Err(_) => break,
        }
        days.extend(counted.website(offer).await.unwrap_or_default());
    }
    Ok(db.whatsapp_template_days_came(days).await? || new)
}

/// Where Meta counts offers beside their messages.
struct Counted<'a> {
    meta: Meta<'a>,
    account: &'a WhatsAppAccount,
    /// By Meta's id of each template the id under which it counts.
    places: HashMap<String, String>,
    days: (String, String),
}

impl Counted<'_> {
    async fn new<'a>(
        meta: Meta<'a>,
        account: &'a WhatsAppAccount,
        (since, now): (i64, i64),
    ) -> Result<Counted<'a>, MetaError> {
        let path = format!("{}/message_templates", account.id);
        let mut with = json!({
            "fields": "id,ad_adset_id", "category": "MARKETING", "limit": AT_ONCE,
        });
        let mut places = HashMap::new();
        for _ in 0..MOST_PARTS {
            let said = meta.ask(Method::GET, &path, &with).await?;
            let rows = said["data"].as_array().into_iter().flatten();
            places.extend(rows.filter_map(|row| {
                let text = |name: &str| row[name].as_str().map(str::to_string);
                Some((text("id")?, text("ad_adset_id")?))
            }));
            match &said["paging"]["cursors"]["after"] {
                Value::String(after) if said["paging"]["next"].is_string() => {
                    with["after"] = after.as_str().into();
                }
                _ => break,
            }
        }
        Ok(Counted {
            meta,
            account,
            places,
            days: (day(since), day(now)),
        })
    }

    async fn ask(
        &self,
        offer: &WhatsAppTemplateAtMeta,
        with: Value,
    ) -> Result<Option<Value>, MetaError> {
        let Some(place) = self.places.get(&offer.meta_id) else {
            return Ok(None);
        };
        let path = format!("{place}/insights");
        self.meta.ask(Method::GET, &path, &with).await.map(Some)
    }

    /// How similar businesses do. Meta looks back 30 days by itself.
    async fn others(&self, offer: &WhatsAppTemplateAtMeta) -> Result<Option<Compared>, MetaError> {
        let with = json!({ "fields": OthersReach::ASKED });
        let said = self.ask(offer, with).await?;
        let others = said.as_ref().and_then(OthersReach::read);
        Ok(others.map(|others| Compared {
            country: self.account.country.clone().unwrap_or_default(),
            day: others.day,
            read: others.read,
            tapped: others.tapped,
        }))
    }

    /// What people did on the website by day, when it is connected.
    async fn website(
        &self,
        offer: &WhatsAppTemplateAtMeta,
    ) -> Result<Vec<WhatsAppTemplateDay>, MetaError> {
        if kept::<String>(self.account, WEBSITE).is_none() {
            return Ok(Vec::new());
        }
        let said = self.ask(offer, by_day(&self.days)).await?;
        let days = said.iter().flat_map(WebsiteDay::read_all);
        Ok(days
            .map(|day| WhatsAppTemplateDay {
                template: offer.name.clone(),
                language: offer.language.clone(),
                day: day.day,
                added_to_cart: day.added_to_cart,
                purchases: day.purchases,
                sales: day.sales,
                // Only a day whose messages Meta counted has its currency.
                ..WhatsAppTemplateDay::default()
            })
            .collect())
    }
}

/// What Meta is asked with to say what people did on the website by day.
fn by_day((since, until): &(String, String)) -> Value {
    json!({
        "fields": WebsiteDay::ASKED,
        "time_range": { "since": since, "until": until },
        "time_increment": 1,
        "limit": MOST_DAYS,
    })
}

/// A moment as Meta writes its day.
fn day(at: i64) -> String {
    let at = Timestamp::from_second(at).unwrap_or_default();
    at.strftime("%F").to_string()
}

/// What people did on the website after the messages of one campaign where Meta chooses, which
/// Meta counts at `place`. Nothing when the website isn't connected.
pub(in crate::whatsapp) async fn on_website(
    meta: &Meta<'_>,
    account: &WhatsAppAccount,
    place: &str,
    (since, until): (i64, i64),
) -> Option<OnWebsite> {
    kept::<String>(account, WEBSITE)?;
    let with = by_day(&(day(since), day(until)));
    let path = format!("{place}/insights");
    let said = meta.ask(Method::GET, &path, &with).await.ok()?;
    let days = WebsiteDay::read_all(&said);
    let sum = |of: fn(&WebsiteDay) -> i64| days.iter().map(of).sum::<i64>();
    Some(OnWebsite {
        added_to_cart: sum(|day| day.added_to_cart.into()).unsigned_abs(),
        purchases: sum(|day| day.purchases.into()).unsigned_abs(),
        sales: cost(sum(|day| day.sales), account.currency.as_deref()?),
    })
}

fn object(value: impl Serialize) -> Option<StoredObject> {
    match json!(value) {
        Value::Object(object) => Some(Stored(object)),
        _ => None,
    }
}

async fn keep_compared(
    db: &Database,
    offer: &WhatsAppTemplateAtMeta,
    others: Compared,
) -> anyhow::Result<bool> {
    let (by, key) = (WhatsAppBy::Blank, [offer.name.as_str(), &offer.language]);
    let compared = object(others);
    let found = db.whatsapp_row::<WhatsAppTemplate>(by, &key).await?;
    if found.is_none_or(|found| found.compared == compared) {
        return Ok(false);
    }
    let keep = move |row: &mut WhatsAppTemplate| row.compared = compared;
    Ok(db.change_whatsapp_row(by, &key, keep).await?.is_some())
}

/// Brings each campaign of the last time up to what Meta counted for its template. Gives whether
/// anything is new.
pub(in crate::whatsapp) async fn count_campaigns(
    db: &Database,
    account: &WhatsAppAccount,
    now: i64,
) -> anyhow::Result<bool> {
    let website = kept::<String>(account, WEBSITE).is_some();
    let mut new = false;
    for counted in db
        .whatsapp_campaigns_counted(now - CAMPAIGN_DAYS * DAY)
        .await?
    {
        let (by, key) = (WhatsAppBy::Blank, [counted.campaign.as_str()]);
        let Some(found) = db.whatsapp_row::<WhatsAppCampaign>(by, &key).await? else {
            continue;
        };
        let tapped = counted.tapped.max(found.tapped);
        let currency = counted
            .currency
            .or(found.currency)
            .or(account.currency.clone());
        let currency = currency.unwrap_or_default();
        let did = OnWebsite {
            added_to_cart: counted.added_to_cart.unsigned_abs().into(),
            purchases: counted.purchases.unsigned_abs().into(),
            sales: cost(counted.sales, &currency),
        };
        // Nothing is no result of a campaign from before Meta was asked about the website.
        let asked = found.started_at.is_some_and(|at| at >= now - BACK * DAY);
        let known = asked || did.added_to_cart > 0 || did.purchases > 0;
        let brought = (
            tapped,
            counted.cost.filter(|cost| *cost > 0).unwrap_or(found.cost),
            match website && counted.offer && tapped > 0 && known {
                true => object(did),
                false => found.website.clone(),
            },
        );
        if brought == (found.tapped, found.cost, found.website) {
            continue;
        }
        let keep = move |row: &mut WhatsAppCampaign| {
            (row.tapped, row.cost, row.website) = brought;
            row.currency = Some(currency).filter(|currency| !currency.is_empty());
        };
        new |= db.change_whatsapp_row(by, &key, keep).await?.is_some();
    }
    Ok(new)
}
