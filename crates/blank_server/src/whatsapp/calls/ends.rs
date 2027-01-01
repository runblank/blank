//! Ends calls whose end Meta never told, so that nothing rings for good, and those of people
//! who are gone, so that nobody listens to silence.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use blank_db::{Database, WhatsAppBy, WhatsAppCall};

use super::{ENDED, RINGING, RINGS_AT_MOST, hung_up, moment, over, told};
use crate::shared::Shared;

/// How long somebody can be on a call, in seconds, before it surely is over.
const TALKS_AT_MOST: i64 = 24 * 60 * 60;

/// How long somebody on a call can be without a line to Blank before the call ends.
const GONE_AFTER: Duration = Duration::from_secs(15);

/// How often whoever is on a call is asked for a sign of life.
const ASKS_FOR_SIGN: Duration = Duration::from_secs(5);

/// The longest rest when no call is open.
const REST: Duration = Duration::from_secs(60 * 60);

/// How long until the calls are looked at again after the database had trouble.
const AFTER_TROUBLE: Duration = Duration::from_secs(5);

/// Looks after the open calls for as long as the server runs.
pub(crate) async fn work(shared: Arc<Shared>) {
    let mut watch = shared.workspace_watch();
    let mut there = HashMap::new();
    loop {
        let began = shared.whatsapp.calls.began.notified();
        let rest = match shared.database().filter(|_| !shared.is_moving()) {
            Some(db) => match look(&shared, &db, &mut there).await {
                Ok(rest) => rest,
                Err(error) => {
                    tracing::warn!(reason = %error.root_cause(), "the open calls wait");
                    AFTER_TROUBLE
                }
            },
            None => AFTER_TROUBLE,
        };
        tokio::select! {
            () = began => {}
            () = tokio::time::sleep(rest) => {}
            opened = watch.changed() => if opened.is_err() { return },
        }
    }
}

/// Ends the calls that can't go on any more, and gives how long until the next one may be one.
/// `there` holds when each person on a call, by login, was last known to be there.
async fn look(
    shared: &Arc<Shared>,
    db: &Database,
    there: &mut HashMap<String, Instant>,
) -> anyhow::Result<Duration> {
    let calls = db.whatsapp_calls_open(WhatsAppBy::Blank).await?;
    there.retain(|login, _| calls.iter().any(|call| call.login.as_ref() == Some(login)));
    let people = shared.live_people();
    for login in calls.iter().filter_map(|call| call.login.as_ref()) {
        // Whoever took a call a moment ago was there, and so was everybody before a restart.
        let last = there.entry(login.clone()).or_insert_with(Instant::now);
        if let Some(person) = people.iter().find(|person| person.login() == login) {
            *last = person.heard().map_or(*last, |heard| heard.max(*last));
            person.ask_for_sign();
        }
    }
    let (gone, calls): (Vec<_>, Vec<_>) = calls.into_iter().partition(|call| {
        let last = call.login.as_ref().and_then(|login| there.get(login));
        last.is_some_and(|last| last.elapsed() >= GONE_AFTER)
    });
    for call in gone {
        left_behind(shared, db, call).await?;
    }
    let rest = forgotten(shared, db, calls).await?;
    let left = |last: &Instant| GONE_AFTER.saturating_sub(last.elapsed()).min(ASKS_FOR_SIGN);
    Ok(there.values().map(left).fold(rest, Duration::min))
}

/// Ends the call of somebody who quit Blank or lost the line to it.
async fn left_behind(
    shared: &Arc<Shared>,
    db: &Database,
    call: WhatsAppCall,
) -> anyhow::Result<()> {
    let login = call.login.clone();
    let changed =
        db.change_whatsapp_row::<WhatsAppCall>(WhatsAppBy::Blank, &[&call.id], move |row| {
            if row.login == login {
                over(row, moment());
            }
        });
    let ended = changed.await?.filter(|row| row.state == ENDED);
    if let Some(row) = ended {
        hung_up(shared, &row).await;
    }
    Ok(())
}

/// Ends those of the calls that have gone on for too long, and gives how long until the next
/// one has.
async fn forgotten(
    shared: &Arc<Shared>,
    db: &Database,
    calls: Vec<WhatsAppCall>,
) -> anyhow::Result<Duration> {
    let (by, now) = (WhatsAppBy::Blank, moment());
    let mut rest = REST;
    for call in calls {
        let left = goes_on_until(&call) - now;
        if let Ok(left @ 1..) = u64::try_from(left) {
            rest = rest.min(Duration::from_secs(left));
            continue;
        }
        let changed = db.change_whatsapp_row::<WhatsAppCall>(by, &[&call.id], move |row| {
            if goes_on_until(row) <= now {
                over(row, now);
            }
        });
        if let Some(row) = changed.await? {
            shared.whatsapp.calls.sounds().remove(&row.id);
            told(shared, &row);
        }
    }
    Ok(rest)
}

fn goes_on_until(call: &WhatsAppCall) -> i64 {
    match call.state == RINGING {
        true => call.started_at + RINGS_AT_MOST,
        false => call.answered_at.unwrap_or(call.started_at) + TALKS_AT_MOST,
    }
}
