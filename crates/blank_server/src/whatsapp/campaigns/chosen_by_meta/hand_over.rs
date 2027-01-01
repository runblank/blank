//! Hands a campaign over to Meta: the list of its people, and a template of its own with the
//! budget, which Meta reviews before anybody gets it.

use std::{
    collections::HashSet,
    sync::{Mutex, PoisonError},
};

use blank_db::{
    Database, WhatsAppAccount, WhatsAppBy, WhatsAppCampaign, WhatsAppNumber, WhatsAppTemplate,
};
use blank_protocol::whatsapp::{LooksFor, MetaChooses};
use blank_whatsapp::{
    Chooses, ChosenTemplate, LooksFor as Looks, OfferChanges, Refusal,
    refusals::campaigns::not_turned_on,
};
use reqwest::Method;
use serde_json::json;

use super::{AtMeta, asked_of, lists, shop, values_of, write};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        files::wont_work,
        functions::broke,
        meta::{Meta, MetaError},
        offers,
        templates::{self, asked::Handed},
    },
};

/// How long from now a campaign begins at the earliest, in seconds. Meta wants a moment that is
/// still to come once it reads it.
pub(super) const SOON: i64 = 5 * 60;

/// The longest name of a template, without the number behind it.
const LONGEST: usize = 480;

/// The campaigns that are being handed over right now, by name. Nobody else touches these.
#[derive(Default)]
pub(crate) struct Handing(Mutex<HashSet<String>>);

/// One of them, until it is dropped.
pub(super) struct Alone<'a>(&'a Handing, String);

impl Handing {
    /// Nothing when somebody hands it over already.
    pub(super) fn begin(&self, campaign: &str) -> Option<Alone<'_>> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let first = all.insert(campaign.to_string());
        first.then(|| Alone(self, campaign.to_string()))
    }
}

impl Drop for Alone<'_> {
    fn drop(&mut self) {
        let mut all = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(&self.1);
    }
}

/// What Meta is told about whom it chooses and for how long.
pub(super) fn chooses(asked: &MetaChooses, number: &WhatsAppNumber, list: &str) -> Chooses {
    Chooses {
        number: number.meta_id.clone().unwrap_or_default(),
        list: list.to_string(),
        looks_for: match asked.looks_for {
            LooksFor::MostDeliveries => Looks::Deliveries,
            LooksFor::MostLinkTaps => Looks::LinkTaps,
        },
        budget: asked.budget.amount,
        each_day: asked.each_day,
        starts: asked.starts,
        ends: asked.ends,
    }
}

/// The template of a campaign as Meta fills it in by itself.
pub(super) fn template_of(
    row: &WhatsAppCampaign,
    template: &WhatsAppTemplate,
    names: &[String],
) -> Result<ChosenTemplate, Refusal> {
    let whole = templates::template(template);
    let chosen = ChosenTemplate::new(&whole, &values_of(row), names);
    chosen.ok_or_else(|| wont_work("template", &template.name))
}

/// Keeps what Meta has of a campaign.
async fn keep(
    db: &Database,
    campaign: &str,
    change: impl FnOnce(&mut WhatsAppCampaign, &mut AtMeta) + Send + 'static,
) -> Result<(), Vec<Refusal>> {
    let change = move |row: &mut WhatsAppCampaign| {
        let mut at_meta = AtMeta::of(row);
        change(row, &mut at_meta);
        if let Some(asked) = asked_of(row) {
            write(row, &asked, &at_meta);
        }
    };
    let kept = db.change_whatsapp_row(WhatsAppBy::Blank, &[campaign], change);
    kept.await.map(drop).map_err(broke)
}

/// Meta's number for something that the business may not do.
const MAY_NOT: i64 = 10;

/// Why Meta doesn't take a campaign. It can have taken back that the business may have any.
fn said_no(no: MetaError) -> Refusal {
    match &no {
        MetaError::No(said) if said.number == MAY_NOT => not_turned_on(),
        _ => no.refusal(),
    }
}

/// Hands over a campaign that waits for its review, or finds it at Meta when that was done
/// before. Gives whether Meta has it now: an answer that didn't arrive leaves that open.
pub(super) async fn hand_over(
    shared: &Shared,
    db: &Database,
    row: &WhatsAppCampaign,
) -> Result<bool, Vec<Refusal>> {
    let (by, no) = (WhatsAppBy::Blank, |no: MetaError| vec![said_no(no)]);
    let account = db.whatsapp_account(by).await.map_err(broke)?;
    let account = account.ok_or_else(|| no(MetaError::NoKey))?;
    let meta = Meta::of(shared, &account.id).map_err(no)?;
    let at_meta = AtMeta::of(row);
    if let Some(name) = &at_meta.template
        && let Some(id) = find(&meta, &account, name).await.map_err(no)?
    {
        keep(db, &row.name, |row, _| row.meta_id = Some(id)).await?;
        return Ok(true);
    }
    let gone = || {
        vec![wont_work(
            "template",
            row.template.as_deref().unwrap_or_default(),
        )]
    };
    let key = [&row.template, &row.language].map(|part| part.as_deref().unwrap_or_default());
    let template = db.whatsapp_row::<WhatsAppTemplate>(by, &key).await;
    let template = template.map_err(broke)?.ok_or_else(gone)?;
    let number = db.whatsapp_row::<WhatsAppNumber>(by, &[&row.number]).await;
    let number = number.map_err(broke)?.ok_or_else(gone)?;
    let mut asked = asked_of(row).ok_or_else(gone)?;
    let chosen = template_of(row, &template, &at_meta.names).map_err(|no| vec![no])?;

    // A list that was begun before may be half full.
    if let Some(list) = &at_meta.list {
        lists::forget(&meta, list).await;
    }
    let list = lists::make(&meta, &account, &row.name).await.map_err(no)?;
    let made = list.clone();
    keep(db, &row.name, |_, at_meta| at_meta.list = Some(made)).await?;
    lists::fill(&meta, db, (&row.name, &list), &chosen, false).await?;

    let now = unix_secs() as i64;
    asked.starts = asked.starts.max(now + SOON);
    let short: String = template.name.chars().take(LONGEST).collect();
    let name = format!("{short}_{now}");
    let handed = Handed::of(shared, db, &meta, chosen.template(), true).await?;
    let country = templates::country(&account);
    let with = chosen.for_review(&name, &handed.ids(country));
    let mut with = with.ok_or_else(gone)?;
    with[Chooses::AT_META] = chooses(&asked, &number, &list).for_meta();
    shop::pick(&meta, &account, row, &number, &chosen, &mut with).await?;
    let changes = chosen.template().changes;
    let changes = changes.filter(|changes| *changes != offers::usual(&account));
    if let Some(changes) = changes {
        with[OfferChanges::AT_META] = changes.for_meta();
    }
    let starts = asked.starts;
    keep(db, &row.name, move |row, at_meta| {
        at_meta.template = Some(name);
        row.goes_out_at = Some(starts);
        row.meta_chooses = Some(super::super::kept::object(&asked));
    })
    .await?;
    let path = format!("{}/message_templates", account.id);
    match meta.ask(Method::POST, &path, &with).await {
        Ok(said) => {
            let id = said["id"].as_str().map(str::to_string);
            let known = id.is_some();
            keep(db, &row.name, |row, _| row.meta_id = id).await?;
            Ok(known)
        }
        Err(MetaError::NoAnswer) => Ok(false),
        Err(other) => Err(no(other)),
    }
}

/// Meta's id of the template with this name, when it has one.
async fn find(
    meta: &Meta<'_>,
    account: &WhatsAppAccount,
    name: &str,
) -> Result<Option<String>, MetaError> {
    let path = format!("{}/message_templates", account.id);
    let with = json!({ "name": name, "fields": "id,name" });
    let said = meta.ask(Method::GET, &path, &with).await?;
    let all = said["data"].as_array().into_iter().flatten();
    // Meta also gives names that only hold this one.
    let found = all
        .filter(|one| one["name"] == name)
        .find_map(|one| one["id"].as_str());
    Ok(found.map(str::to_string))
}

/// Takes everything of a campaign away from Meta again.
pub(super) async fn forget(
    shared: &Shared,
    db: &Database,
    row: &WhatsAppCampaign,
) -> Result<(), Vec<Refusal>> {
    let no = |no: MetaError| vec![no.refusal()];
    let account = db
        .whatsapp_account(WhatsAppBy::Blank)
        .await
        .map_err(broke)?;
    let account = account.ok_or_else(|| no(MetaError::NoKey))?;
    let meta = Meta::of(shared, &account.id).map_err(no)?;
    let at_meta = AtMeta::of(row);
    let id = match (&row.meta_id, &at_meta.template) {
        (Some(id), _) => Some(id.clone()),
        (None, Some(name)) => find(&meta, &account, name).await.map_err(no)?,
        (None, None) => None,
    };
    if let Some(id) = id {
        let ends = json!({ Chooses::AT_META: blank_whatsapp::Turns::ToItsEnd.for_meta() });
        match meta.ask(Method::POST, &id, &ends).await {
            Ok(_) => {}
            // It is gone already.
            Err(MetaError::No(gone)) if gone.number == 100 => {}
            Err(other) => return Err(no(other)),
        }
    }
    if let Some(list) = &at_meta.list {
        lists::forget(&meta, list).await;
    }
    keep(db, &row.name, |row, at_meta| {
        row.meta_id = None;
        (at_meta.template, at_meta.list) = (None, None);
    })
    .await
}
