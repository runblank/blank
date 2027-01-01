//! Looks after the campaigns that Meta has, as long as the server runs: how each stands and
//! why, what it cost and brought, and who doesn't want it any more. Meta tells only some of
//! that by itself.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use blank_db::{Database, WhatsAppAccount, WhatsAppBy, WhatsAppCampaign};
use blank_protocol::whatsapp::{MetaChooses, Part};
use blank_whatsapp::{Chooses, ChosenHas, ChosenStands, TemplateNews};
use reqwest::Method;
use serde_json::json;
use tokio::sync::Notify;

use super::{
    AtMeta, asked_of,
    hand_over::{forget, hand_over},
    lists, write,
};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        campaigns::save::to_drafts,
        meta::{Meta, MetaError},
        news, offers,
        reading::cost,
        templates::figures,
    },
};

/// How often Meta is asked about a campaign: while something has just changed, otherwise, and
/// once it is over.
const SOON: Duration = Duration::from_secs(30);
const EVERY: Duration = Duration::from_secs(5 * 60);
const OVER: Duration = Duration::from_secs(60 * 60);

/// For how long something has just changed, in seconds.
const JUST: i64 = 10 * 60;

/// What the server keeps of the campaigns that Meta has.
#[derive(Default)]
pub(crate) struct Looking {
    woken: Notify,
    last: Mutex<HashMap<String, Instant>>,
    /// The campaigns whose last change has no answer yet.
    unsure: Mutex<HashSet<String>>,
    /// What Meta said last why the template with this id stands as it does.
    titles: Mutex<HashMap<String, String>>,
    /// Which list at Meta somebody was taken out of. Asking Meta twice does no harm.
    taken_out: Mutex<HashSet<(String, String)>>,
}

impl Looking {
    /// Something happened to this campaign.
    pub(super) fn wake(&self, campaign: &str) {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        last.remove(campaign);
        self.woken.notify_one();
    }

    /// Nobody knows whether Meta made a change of this campaign, so it is looked at soon, and
    /// again until Meta says what it has.
    pub(super) fn look_until_known(&self, campaign: &str) {
        self.unsure().insert(campaign.to_string());
        self.wake(campaign);
    }

    fn unsure(&self) -> MutexGuard<'_, HashSet<String>> {
        self.unsure.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether this campaign was looked at long enough ago. Its next turn counts from now, so that
    /// what happens while it is looked at isn't missed.
    fn has_turn(&self, campaign: &str, wait: Duration) -> bool {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let soon = |last: &Instant| last.elapsed() + Duration::from_secs(1) < wait;
        let turn = !last.get(campaign).is_some_and(soon);
        if turn {
            last.insert(campaign.to_string(), Instant::now());
        }
        turn
    }
}

/// Meta tells something about a template. Gives whether it is the one of a campaign.
pub(in crate::whatsapp) async fn heard(
    shared: &Shared,
    db: &Database,
    told: &TemplateNews,
) -> anyhow::Result<bool> {
    let by = WhatsAppBy::Blank;
    let campaign = db.whatsapp_row_of_meta::<WhatsAppCampaign>(by, &told.id);
    let Some(campaign) = campaign.await? else {
        return Ok(false);
    };
    let looking = &shared.whatsapp.at_meta;
    if let Some(title) = told.title.clone() {
        let mut titles = looking
            .titles
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        titles.insert(told.id.clone(), title);
    }
    looking.wake(&campaign.name);
    Ok(true)
}

pub(crate) async fn work(shared: Arc<Shared>) {
    loop {
        if let Some(db) = shared.database().filter(|_| !shared.is_moving())
            && let Err(error) = round(&shared, &db).await
        {
            tracing::warn!(reason = %format!("{error:#}"), "the campaigns at Meta were not read");
        }
        tokio::select! {
            () = tokio::time::sleep(SOON) => {}
            () = shared.whatsapp.at_meta.woken.notified() => {
                // News of the same thing often come together.
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    }
}

/// Looks at every campaign whose turn it is.
async fn round(shared: &Arc<Shared>, db: &Database) -> anyhow::Result<()> {
    let campaigns = db.whatsapp_campaigns_at_meta().await?;
    let Some(account) = db.whatsapp_account(WhatsAppBy::Blank).await? else {
        return Ok(());
    };
    for campaign in campaigns {
        let just = unix_secs() as i64 - campaign.state_at < JUST;
        let looking = &shared.whatsapp.at_meta;
        let wait = match campaign.state.as_str() {
            _ if just || looking.unsure().contains(&campaign.name) => SOON,
            "finished" => OVER,
            _ => EVERY,
        };
        if !looking.has_turn(&campaign.name, wait) {
            continue;
        }
        if let Err(error) = look_at(shared, db, &account, campaign).await {
            tracing::info!(reason = %format!("{error:#}"), "a campaign at Meta was not looked at");
        }
    }
    Ok(())
}

async fn look_at(
    shared: &Arc<Shared>,
    db: &Database,
    account: &WhatsAppAccount,
    row: WhatsAppCampaign,
) -> anyhow::Result<()> {
    let Some(id) = row.meta_id.clone() else {
        return again(shared, db, &row).await;
    };
    let meta = Meta::of(shared, &account.id).map_err(why)?;
    let with = json!({ "fields": format!("status,ad_adset_id,{}", Chooses::AT_META) });
    let title = {
        let titles = &shared.whatsapp.at_meta.titles;
        let titles = titles.lock().unwrap_or_else(PoisonError::into_inner);
        titles.get(&id).cloned()
    };
    let unsure = shared.whatsapp.at_meta.unsure().remove(&row.name);
    let (stands, has, place) = match meta.ask(Method::GET, &id, &with).await {
        Ok(said) => {
            let stands = ChosenStands::read(&said);
            let stands = stands.map(|stands| stands.because(title.as_deref()));
            let place = said["ad_adset_id"].as_str().map(str::to_string);
            (stands, ChosenHas::read(&said), place)
        }
        // Somebody deleted it at Meta.
        Err(MetaError::No(no)) if no.number == 100 => {
            let gone = ChosenStands {
                state: "stopped",
                why: Some("TEMPLATE_DELETED".to_string()),
            };
            (Some(gone), None, None)
        }
        Err(no) => {
            if unsure && no.is_for_now() {
                shared.whatsapp.at_meta.unsure().insert(row.name.clone());
            }
            return Err(why(no));
        }
    };
    let now = unix_secs() as i64;
    let stands = stands.filter(|_| row.state != "finished");
    let over = stands
        .as_ref()
        .is_some_and(|stands| stands.state == "finished");
    let begun = row.started_at.is_some()
        || stands
            .as_ref()
            .is_some_and(|stands| stands.state == "sending");
    let brought = match begun {
        true => brought(&meta, account, (&row, &id), place.as_deref(), now)
            .await
            .inspect_err(|error| {
                tracing::info!(reason = %format!("{error:#}"), "a campaign's figures were not read");
            })
            .ok(),
        false => None,
    };
    let list = AtMeta::of(&row).list;
    let had = asked_of(&row);
    let change = move |row: &mut WhatsAppCampaign| {
        // Somebody may be changing it at this moment, and then what Meta had is old.
        let asked = asked_of(row).filter(|asked| had.as_ref().is_some_and(|had| same(had, asked)));
        if let Some((has, asked)) = has.zip(asked).filter(|_| row.state != "finished") {
            take_in(row, has, asked);
        }
        if let Some(stands) = stands.filter(|_| row.state != "finished" && row.meta_id == Some(id))
        {
            if row.state != stands.state {
                (row.state, row.state_at) = (stands.state.to_string(), now);
            }
            row.why = stands.why;
        }
        if row.state == "sending" {
            row.started_at = row.started_at.or(Some(now));
        }
        if row.state == "finished" {
            row.ended_at = row.ended_at.or(Some(now));
        }
        if let Some(brought) = brought {
            brought.keep(row);
        }
        if let Some(asked) = asked_of(row).filter(|_| over) {
            let at_meta = AtMeta {
                list: None,
                ..AtMeta::of(row)
            };
            write(row, &asked, &at_meta);
        }
    };
    let before = row.clone();
    let changed = db
        .change_whatsapp_row(WhatsAppBy::Blank, &[&row.name], change)
        .await?;
    if changed.is_some_and(|now| now != before) {
        news::changed(shared, &[Part::Campaigns], None);
    }
    match list {
        Some(list) if over => lists::forget(&meta, &list).await,
        Some(list) => who_stopped(shared, db, &meta, (&row.name, &list)).await?,
        None => {}
    }
    Ok(())
}

/// Whether the same is asked of Meta.
fn same(one: &MetaChooses, other: &MetaChooses) -> bool {
    let of = |asked: &MetaChooses| {
        let budget = (asked.budget.amount, asked.each_day);
        (budget, asked.starts, asked.ends)
    };
    of(one) == of(other)
}

/// Writes onto a campaign the budget and the time that Meta has for it.
fn take_in(row: &mut WhatsAppCampaign, has: ChosenHas, before: MetaChooses) {
    let mut asked = before.clone();
    (asked.budget.amount, asked.each_day) = (has.budget, has.each_day);
    // A budget in total always has an end.
    asked.ends = has.ends.or(asked.ends.filter(|_| !has.each_day));
    if let Some(starts) = has.starts.filter(|_| row.started_at.is_none()) {
        asked.starts = starts;
    }
    if !same(&before, &asked) {
        row.goes_out_at = Some(asked.starts);
        let at_meta = AtMeta::of(row);
        write(row, &asked, &at_meta);
    }
}

/// Takes whoever doesn't want offers any more out of the list of a campaign.
async fn who_stopped(
    shared: &Arc<Shared>,
    db: &Database,
    meta: &Meta<'_>,
    (campaign, list): (&str, &str),
) -> anyhow::Result<()> {
    let taken_out = || {
        let all = &shared.whatsapp.at_meta.taken_out;
        all.lock().unwrap_or_else(PoisonError::into_inner)
    };
    let of = |phone: &String| (list.to_string(), phone.clone());
    let mut gone = db.whatsapp_choices_gone(campaign).await?;
    {
        let known = taken_out();
        gone.retain(|phone| !known.contains(&of(phone)));
    }
    if gone.is_empty() {
        return Ok(());
    }
    lists::take_out(meta, list, &gone).await.map_err(why)?;
    taken_out().extend(gone.iter().map(of));
    db.whatsapp_leave_out_choices(campaign, gone).await?;
    news::changed(shared, &[Part::Campaigns], None);
    Ok(())
}

/// What Meta charged and counted for the template of a campaign.
struct Brought {
    /// In ten-thousandths of the currency: everything, and only today.
    cost: i64,
    today: i64,
    tapped: i32,
    website: Option<blank_db::StoredObject>,
    currency: String,
}

impl Brought {
    fn keep(self, row: &mut WhatsAppCampaign) {
        row.tapped = row.tapped.max(self.tapped);
        row.cost = row.cost.max(self.cost);
        row.website = self.website.or(row.website.take());
        if let Some(mut asked) = asked_of(row) {
            let spent = if asked.each_day { self.today } else { row.cost };
            asked.spent = cost(spent, &self.currency);
            let at_meta = AtMeta::of(row);
            write(row, &asked, &at_meta);
        }
        row.currency = Some(self.currency).filter(|currency| !currency.is_empty());
    }
}

async fn brought(
    meta: &Meta<'_>,
    account: &WhatsAppAccount,
    (row, id): (&WhatsAppCampaign, &str),
    place: Option<&str>,
    now: i64,
) -> anyhow::Result<Brought> {
    const DAY: i64 = 86_400;
    let since = row.started_at.unwrap_or(now).div_euclid(DAY) * DAY;
    let days = figures::of_chosen(meta, &account.id, id, (since, now))
        .await
        .map_err(why)?;
    let currency = account.currency.clone().unwrap_or_default();
    let today = now.div_euclid(DAY) * DAY;
    let website = match place {
        Some(place) => offers::on_website(meta, account, place, (since, now)).await,
        None => None,
    };
    Ok(Brought {
        cost: days.iter().map(|day| day.cost).sum(),
        today: days
            .iter()
            .filter(|day| day.day >= today)
            .map(|day| day.cost)
            .sum(),
        tapped: days.iter().map(|day| day.tapped).sum(),
        website: website.as_ref().map(super::super::kept::object),
        currency,
    })
}

/// Hands one over again whose answer from Meta didn't arrive, or that was on its way when the
/// server stopped. When Meta doesn't want it, it is a draft again.
async fn again(shared: &Arc<Shared>, db: &Database, row: &WhatsAppCampaign) -> anyhow::Result<()> {
    let Some(_alone) = shared.whatsapp.handing.begin(&row.name) else {
        return Ok(());
    };
    let by = WhatsAppBy::Blank;
    let Some(row) = db
        .whatsapp_row::<WhatsAppCampaign>(by, &[&row.name])
        .await?
    else {
        return Ok(());
    };
    if row.meta_id.is_some() || !matches!(row.state.as_str(), "in review" | "sending") {
        return Ok(());
    }
    let waits = |row: &mut WhatsAppCampaign| {
        (row.state, row.started_at) = ("in review".to_string(), None);
    };
    db.change_whatsapp_row(by, &[&row.name], waits).await?;
    let said = hand_over(shared, db, &row).await;
    if let Err(no) = said {
        let no = no.into_iter().next().map(|no| no.why).unwrap_or_default();
        tracing::info!(reason = no, "a campaign could not be handed over to Meta");
        // While Meta can't be reached, it is tried again.
        let lost = |_| anyhow::anyhow!("Meta did not take a campaign back");
        forget(shared, db, &row).await.map_err(lost)?;
        db.change_whatsapp_row(by, &[&row.name], to_drafts).await?;
        db.whatsapp_forget_choices(&row.name).await?;
    }
    news::changed(shared, &[Part::Campaigns], None);
    Ok(())
}

/// Why Meta gave nothing, for the log: only its numbers.
fn why(error: MetaError) -> anyhow::Error {
    crate::whatsapp::templates::copy::why(error)
}
