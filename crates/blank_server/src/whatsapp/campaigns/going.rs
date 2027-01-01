//! Looks after campaigns on their way until nobody waits any more, also while nobody has Blank
//! open. Everything stands in the tables, so a restart goes on where it stopped.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use anyhow::Context;
use blank_db::{
    Database, WhatsAppBy, WhatsAppCampaign, WhatsAppGoing, WhatsAppNumber, WhatsAppRoom,
    WhatsAppTemplate,
};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{Clock, refusals::ONE_DAY};
use tokio::sync::Notify;

use super::{
    due::begin,
    ready::{called, troubles},
    stops::{refused, stands_now, stop},
    values::Writes,
};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        news,
        outbox::{self, Waiting},
        send::{Stands, count_again, people_left},
    },
};

/// The shortest time between two looks at the campaigns, and the longest.
const LOOKS_EVERY: Duration = Duration::from_secs(1);
const LOOKS_AT_LEAST: Duration = Duration::from_secs(300);

/// When to look again at a campaign that waits for something: for the first people to react,
/// for room under the day's limit, or for whatever went wrong to be over.
const WAITS: Duration = Duration::from_secs(60);
const AFTER_TROUBLE: Duration = Duration::from_secs(30);

/// How many people are taken at once, and by a number that Meta made fast. More are taken when
/// fewer than half of them are left.
const AT_ONCE: u32 = 300;
const AT_ONCE_FAST: u32 = 2_100;

/// How many of them are taken in one step.
const STEP: u32 = 150;

/// How long a number rests once Meta says that it writes to too many people.
const REST: Duration = Duration::from_secs(3_600);

/// What the server keeps of the campaigns that go out.
#[derive(Default)]
pub(crate) struct Going {
    woken: Notify,
    /// Until when these numbers rest.
    resting: Mutex<HashMap<String, Instant>>,
}

impl Going {
    /// Something happened that a campaign may wait for.
    pub(in crate::whatsapp) fn wake(&self) {
        self.woken.notify_one();
    }

    fn rest(&self, number: &str) {
        let mut resting = self.resting.lock().unwrap_or_else(PoisonError::into_inner);
        resting.insert(number.to_string(), Instant::now() + REST);
    }

    /// How much longer a number rests.
    fn rests(&self, number: &str) -> Option<Duration> {
        let resting = self.resting.lock().unwrap_or_else(PoisonError::into_inner);
        let left = resting.get(number)?.checked_duration_since(Instant::now());
        left.filter(|left| !left.is_zero())
    }
}

/// Looks after the campaigns as long as the server runs.
pub(crate) async fn work(shared: Arc<Shared>) {
    let mut watch = shared.workspace_watch();
    let mut counted = None;
    loop {
        // While the business moves, nothing goes out from here.
        let Some(db) = shared.database().filter(|_| !shared.is_moving()) else {
            tokio::select! {
                changed = watch.changed() => if changed.is_err() {
                    return;
                },
                () = tokio::time::sleep(AFTER_TROUBLE) => {}
            }
            continue;
        };
        let wait = round(&shared, &db, &mut counted)
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(reason = %format!("{error:#}"), "the campaigns were not looked at");
                AFTER_TROUBLE
            });
        tokio::time::sleep(LOOKS_EVERY).await;
        tokio::select! {
            () = tokio::time::sleep(wait.saturating_sub(LOOKS_EVERY)) => {}
            () = shared.whatsapp.campaigns.woken.notified() => {}
        }
    }
}

/// Looks at every campaign that has something to do, and gives when to look again.
async fn round(
    shared: &Arc<Shared>,
    db: &Database,
    counted: &mut Option<Instant>,
) -> anyhow::Result<Duration> {
    if counted.is_none_or(|at| at.elapsed() >= LOOKS_AT_LEAST) {
        *counted = Some(Instant::now());
        count_again(shared, db).await?;
    }
    db.whatsapp_messages_lost(ONE_DAY).await?;
    let (now, next) = db.whatsapp_campaigns_now().await?;
    let until = next.map(|at| at.saturating_sub(unix_secs() as i64).max(0));
    let until = until.map(|seconds| Duration::from_secs(seconds.unsigned_abs()));
    let mut wait = until.unwrap_or(LOOKS_AT_LEAST).min(LOOKS_AT_LEAST);
    for campaign in now {
        // What goes wrong with one doesn't stop the others.
        let next = look_after(shared, db, &campaign).await;
        wait = wait.min(next.unwrap_or_else(|error| {
            tracing::warn!(reason = %format!("{error:#}"), "a campaign was not looked after");
            AFTER_TROUBLE
        }));
    }
    Ok(wait)
}

async fn look_after(
    shared: &Arc<Shared>,
    db: &Database,
    campaign: &WhatsAppCampaign,
) -> anyhow::Result<Duration> {
    if campaign.state == "scheduled" {
        begin(shared, db, campaign).await?;
        return Ok(LOOKS_EVERY);
    }
    let going = db.whatsapp_going(&campaign.name).await?;
    let account = db.whatsapp_account(WhatsAppBy::Blank).await?;
    let stands = Stands {
        account,
        clock: Clock::of(Some(db.time_zone())),
        now: unix_secs() as i64,
    };
    if let Some(why) = going.stops.as_deref() {
        if refused(shared, db, campaign, &stands, why).await? {
            shared.whatsapp.campaigns.rest(&campaign.number);
        }
        return Ok(LOOKS_EVERY);
    }
    if going.wait == 0 {
        return over(shared, db, campaign, &going).await;
    }
    let by = WhatsAppBy::Blank;
    let number = db.whatsapp_row::<WhatsAppNumber>(by, &[&campaign.number]);
    let number = number.await?.context("the number of a campaign")?;
    let key = [&campaign.template, &campaign.language];
    let key = key.map(|part| part.as_deref().unwrap_or_default());
    let Some(template) = db.whatsapp_row::<WhatsAppTemplate>(by, &key).await? else {
        stop(shared, db, campaign, Some("TEMPLATE_DELETED")).await?;
        return Ok(LOOKS_AT_LEAST);
    };
    if let Some((stops, _)) = troubles(&stands, &number, &template).first() {
        stop(shared, db, campaign, called(*stops)).await?;
        return Ok(LOOKS_AT_LEAST);
    }
    let state = if going.held > 0 { "held" } else { "sending" };
    stands_now(shared, db, campaign, state).await?;
    if going.queued > i64::from(at_once(&number) / 2) {
        return Ok(LOOKS_EVERY);
    }
    match shared.whatsapp.campaigns.rests(&number.name) {
        Some(rests) => Ok(rests),
        None => take(shared, db, campaign, (&number, &template), &stands).await,
    }
}

/// Nobody waits for their turn any more.
async fn over(
    shared: &Arc<Shared>,
    db: &Database,
    campaign: &WhatsAppCampaign,
    going: &WhatsAppGoing,
) -> anyhow::Result<Duration> {
    let (state, wait) = match (going.held, going.queued + going.handed) {
        (0, 0) => ("finished", LOOKS_AT_LEAST),
        (0, _) => ("sending", LOOKS_EVERY),
        _ => ("held", WAITS),
    };
    stands_now(shared, db, campaign, state).await?;
    Ok(wait)
}

fn at_once(number: &WhatsAppNumber) -> u32 {
    let fast = number.fast && !number.on_phone;
    if fast { AT_ONCE_FAST } else { AT_ONCE }
}

/// Takes the next people, as many as can be written to now, and hands their messages over.
async fn take(
    shared: &Arc<Shared>,
    db: &Database,
    campaign: &WhatsAppCampaign,
    (number, template): (&WhatsAppNumber, &WhatsAppTemplate),
    stands: &Stands,
) -> anyhow::Result<Duration> {
    let most = number
        .people_a_day
        .and_then(|most| u32::try_from(most).ok());
    let writes = Arc::new(Writes::new(db, campaign, template, stands).await?);
    let (mut some, mut full) = (false, false);
    // In small steps, so that nothing else waits long for the tables.
    for _ in 0..at_once(number).div_ceil(STEP) {
        let room = WhatsAppRoom {
            people: STEP,
            first: left(db, most).await?,
            offer: template.category == "Marketing",
        };
        let writes = writes.clone();
        let write = move |turn: &_| writes.message(turn);
        let turns = db.take_whatsapp_turns(&campaign.name, room, write).await?;
        full = turns.full;
        if turns.messages.is_empty() {
            break;
        }
        some = true;
        let waiting = turns.messages.into_iter().map(|(message, chat)| Waiting {
            message,
            chat,
            one_of_many: true,
        });
        outbox::hand_over(shared, number, waiting);
    }
    if some {
        if let Some(left) = left(db, most).await? {
            people_left(db, left).await?;
        }
        news::changed(shared, &[Part::Campaigns, Part::Standing], None);
    }
    Ok(if full { WAITS } else { LOOKS_EVERY })
}

/// How many people can still be written to first today, of this many.
async fn left(db: &Database, most: Option<u32>) -> anyhow::Result<Option<u32>> {
    let Some(most) = most else {
        return Ok(None);
    };
    let written = db.whatsapp_written_first("").await?.people;
    Ok(Some(most.saturating_sub(written)))
}
