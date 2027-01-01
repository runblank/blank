//! What Meta sends, worked off in the order it came in. Each event is kept in the database
//! until everything in it is taken in, so nothing is lost when this server stops. What can't
//! be taken in yet stays and holds nothing else up.

use std::{sync::Arc, time::Duration};

use blank_db::{Database, WhatsAppBy, WhatsAppEvent, WhatsAppNumber};
use blank_whatsapp::events::{Change, GROUP_FIELDS};
use serde_json::{Value, json};

use crate::shared::Shared;
use joined::{Joined, joined};

mod apart;
mod aside;
mod calls;
mod chats;
mod contacts;
mod groups;
mod joined;
mod reports;

/// How many events are read at once.
const AT_ONCE: u32 = 100;

/// The longest rest when nothing comes in.
const REST: Duration = Duration::from_secs(60 * 60);

/// How long until the events are read again after the database had trouble.
const AFTER_TROUBLE: Duration = Duration::from_secs(5);

/// How long something waits for what it is about, such as a reaction for its message. Meta
/// itself tries to deliver an event for seven days.
const WAITS: i64 = 8 * 24 * 60 * 60;

/// How long what can't be read rests before it is tried again, by a newer Blank perhaps.
const UNREAD_RESTS: u32 = 24 * 60 * 60;

/// The longest and the shortest time between two tries, in seconds.
const TRIED_AGAIN: (i64, i64) = (2, 6 * 60 * 60);

/// What is left of a change, each part as a change of its own, with why.
type Left = Vec<(Value, Why)>;

/// Why something of an event is left. None of it says who or what it is about.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Why {
    /// What it is about isn't here, or not yet.
    NotHere,
    /// It didn't work, and may the next time.
    Failed,
    /// Postgres doesn't keep it, for this reason.
    Refused(String),
    /// Blank can't read it.
    Unread,
}

impl Why {
    fn words(&self) -> &'static str {
        match self {
            Why::NotHere => "what it is about is not here yet",
            Why::Failed => "it could not be taken in",
            Why::Refused(_) => "it could not be kept",
            Why::Unread => "Blank can't read it",
        }
    }

    /// In how many seconds it is tried again when it came in so many seconds ago. What came
    /// just now is tried soon, and what waits long is tried seldom.
    fn again_after(&self, age: i64) -> Option<u32> {
        let (soon, late) = TRIED_AGAIN;
        match self {
            Why::NotHere if age > WAITS => None,
            Why::NotHere | Why::Failed | Why::Refused(_) => {
                u32::try_from((age / 2).clamp(soon, late)).ok()
            }
            Why::Unread => Some(UNREAD_RESTS),
        }
    }
}

/// Works off what Meta sent for as long as the server runs, on any computer that has the
/// business. Calls don't wait for anything else, because somebody hears it ring.
pub(crate) async fn work(shared: Arc<Shared>) {
    tokio::join!(work_off(&shared, false), work_off(&shared, true));
}

async fn work_off(shared: &Arc<Shared>, calls: bool) {
    let mut watch = shared.workspace_watch();
    let mut starts = true;
    loop {
        let came = match calls {
            true => shared.whatsapp.calls.came.notified(),
            false => shared.whatsapp.came.notified(),
        };
        let rest = match shared.database().filter(|_| !shared.is_moving()) {
            Some(db) => match round(shared, &db, calls, &mut starts).await {
                Ok(Some(rest)) => rest,
                Ok(None) => continue,
                Err(error) => {
                    tracing::warn!(reason = %error.root_cause(), "what Meta sent waits");
                    AFTER_TROUBLE
                }
            },
            None => AFTER_TROUBLE,
        };
        tokio::select! {
            () = came => {}
            () = tokio::time::sleep(rest) => {}
            opened = watch.changed() => if opened.is_err() { return },
        }
    }
}

/// Works off what is due. When the server starts, what was set aside comes again first.
async fn round(
    shared: &Arc<Shared>,
    db: &Database,
    calls: bool,
    starts: &mut bool,
) -> anyhow::Result<Option<Duration>> {
    if *starts {
        db.whatsapp_events_from_aside(calls).await?;
        *starts = false;
    }
    some(shared, db, calls).await
}

/// Works off the events that are due. Gives how long until the next one is, or nothing when
/// there can be more at once.
async fn some(
    shared: &Arc<Shared>,
    db: &Database,
    calls: bool,
) -> anyhow::Result<Option<Duration>> {
    let due = db.whatsapp_events_due(calls, AT_ONCE).await?;
    if due.is_empty() {
        let next = db.whatsapp_events_next(calls).await?;
        let next = next.map(|seconds| Duration::from_secs(u64::from(seconds.max(1))));
        return Ok(Some(next.unwrap_or(REST).min(REST)));
    }
    // They are taken out together. When this server stops before that, they are worked off
    // once more, which changes nothing.
    let mut done = Vec::new();
    for Joined { event, others } in joined(due) {
        let place = event.place;
        let nothing_left = one(shared, db, event).await?;
        done.extend(nothing_left.then_some(place));
        done.extend(others);
    }
    db.whatsapp_events_done(done).await?;
    Ok(None)
}

/// Works off one event, and keeps what is left of it. Gives whether nothing is.
async fn one(shared: &Arc<Shared>, db: &Database, event: WhatsAppEvent) -> anyhow::Result<bool> {
    let Some(changes) = Change::all(&event.body) else {
        let why = Why::Unread.words();
        let kept = db.whatsapp_event_failed(event.place, event.body, why, UNREAD_RESTS);
        return kept.await.map(|()| false);
    };
    let goes_apart = |change: &Change| apart::goes(change.field);
    let (apart, changes): (Vec<_>, Vec<_>) = changes.into_iter().partition(goes_apart);
    if !apart.is_empty() && changes.is_empty() {
        return apart::work(shared, db, &event).await.map(|()| false);
    }
    if !apart.is_empty() {
        let apart = apart
            .iter()
            .map(|change| again(change, change.whole.clone()));
        let event = json!({ "entry": apart.collect::<Vec<_>>() });
        db.whatsapp_event_came(event).await?;
    }
    let mut left = Vec::new();
    for change in &changes {
        let rest = aside::take_all(shared, db, change).await?;
        left.extend(
            rest.into_iter()
                .map(|(rest, why)| (again(change, rest), why)),
        );
    }
    keep(db, &event, left).await
}

/// Takes in one change, by what it is about. Each part of WhatsApp that Meta tells something
/// has its line here, or in `apart` when Meta has to be asked about it first.
async fn take(shared: &Arc<Shared>, db: &Database, change: &Change<'_>) -> anyhow::Result<Left> {
    match change.field {
        "messages" | "smb_message_echoes" | "history" | "user_preferences" => {
            chats::take(shared, db, change).await
        }
        "calls" => calls::take(shared, db, change).await,
        "smb_app_state_sync" => contacts::take(shared, db, change).await,
        field if GROUP_FIELDS.contains(&field) => groups::take(shared, db, change).await,
        _ => Ok(vec![(change.whole.clone(), Why::Unread)]),
    }
}

/// An entry of an event with only this change in it.
fn again(change: &Change, rest: Value) -> Value {
    let (account, time) = (&change.entry["id"], &change.entry["time"]);
    json!({ "id": account, "time": time, "changes": [rest] })
}

/// Keeps what is left of an event for later. Gives whether nothing is.
async fn keep(db: &Database, event: &WhatsAppEvent, left: Left) -> anyhow::Result<bool> {
    let (refused, left) = aside::apart(left);
    let again = |why: &Why| why.again_after(event.age);
    let stays = aside::put_off(db, event, refused, left.is_empty()).await?;
    let left: Vec<_> = left
        .into_iter()
        .filter_map(|(entry, why)| {
            let seconds = again(&why)?;
            Some((entry, why, seconds))
        })
        .collect();
    let soonest = left.iter().map(|(.., seconds)| *seconds).min();
    let why = left.iter().map(|(_, why, _)| why).max().map(Why::words);
    let (Some(soonest), Some(why)) = (soonest, why) else {
        return Ok(!stays);
    };
    let entries: Vec<Value> = left.into_iter().map(|(entry, ..)| entry).collect();
    let rest = json!({ "entry": entries });
    db.whatsapp_event_failed(event.place, rest, why, soonest)
        .await?;
    Ok(false)
}

/// The name of the number with this id at Meta.
async fn number(db: &Database, id: &str) -> anyhow::Result<Option<String>> {
    let number = db.whatsapp_row_of_meta::<WhatsAppNumber>(WhatsAppBy::Blank, id);
    Ok(number.await?.map(|number| number.name))
}
