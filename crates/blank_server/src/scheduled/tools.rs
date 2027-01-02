//! What an AI can do with the actions that have a time: read them, move one and say when one
//! it prepares should run.

use blank_core::why_not;
use blank_db::{ActionPart, ActionRow, Database, Outcome, ProposalStatus};
use blank_protocol::Progress;
use blank_whatsapp::Clock;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    shared::{Shared, unix_secs},
    tools::{Said, arguments, broke},
};

/// How many actions of one part are read at most, and how many that are over.
const MOST_WAITING: u32 = 50;
const LATELY: u32 = 10;

/// What `at` is for every tool that can prepare something for later.
pub(crate) fn at_takes() -> Value {
    json!({
        "type": "string",
        "description": "When it should happen, in the workspace's time zone, such as \
                        2027-01-15 09:00. Leave it out for what should happen as soon as the \
                        person says yes. The guide on scheduling says more.",
    })
}

/// The workspace's clock.
pub(crate) fn clock(db: &Database) -> Clock {
    Clock::of(Some(db.time_zone()))
}

/// A time as an AI writes and reads it.
pub(crate) fn written(db: &Database, at: i64) -> String {
    let stamp = clock(db).stamp(at);
    let minutes: String = stamp.chars().take(16).collect();
    minutes.replace('T', " ")
}

/// Reads a time an AI gave, which has to be still to come.
pub(crate) fn time_of(db: &Database, at: &str) -> Result<i64, String> {
    let now = unix_secs() as i64;
    let read = clock(db).read(at).filter(|_| at.contains(':'));
    match read {
        Some(at) if at > now => Ok(at),
        Some(_) => Err(format!(
            "{at} has passed. It is {} now in {}.",
            written(db, now),
            db.time_zone()
        )),
        None => Err(format!(
            "{at} is no day and time. Write it like 2027-01-15 09:00, in the time zone {}.",
            db.time_zone()
        )),
    }
}

/// What an AI is told once something with a time waits for a yes.
pub(crate) fn waits_until(db: &Database, at: i64) -> String {
    format!(
        "It now waits on Today for a person's yes. After that Blank runs it by itself at {}, \
         exactly as it is. Nothing changes until then.",
        written(db, at)
    )
}

/// What the `scheduled` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScheduledAsked {}

pub(crate) fn scheduled_takes() -> Value {
    json!({
        "type": "object",
        "properties": {},
        "additionalProperties": false,
    })
}

/// Reads what runs, what waits for its time and what ran lately, as plain text.
pub(crate) async fn scheduled(db: &Database, given: Value) -> Said {
    if let Err(said) = arguments::<ScheduledAsked>(given) {
        return said;
    }
    let parts = [
        (ActionPart::Running, "Running", MOST_WAITING),
        (ActionPart::Scheduled, "Scheduled", MOST_WAITING),
        (ActionPart::Over, "Ran lately", LATELY),
    ];
    let mut text = Vec::new();
    for (part, heading, limit) in parts {
        let (rows, count) = match db.actions(part, String::new(), None, limit).await {
            Ok(read) => read,
            Err(error) => return broke(error),
        };
        if rows.is_empty() {
            continue;
        }
        let left = count.saturating_sub(rows.len() as u64);
        text.push(format!("{heading} ({count})"));
        for row in rows {
            match line(db, &row).await {
                Ok(line) => text.push(line),
                Err(error) => return broke(error),
            }
        }
        if left > 0 {
            text.push(format!("and {left} more"));
        }
    }
    if text.is_empty() {
        return Said::yes("Nothing is scheduled, and nothing ran at a time yet.");
    }
    Said::yes(text.join("\n"))
}

async fn line(db: &Database, row: &ActionRow) -> anyhow::Result<String> {
    let found = db.action(row.id).await?;
    let (card, error) = found
        .map(|action| (action.card, action.error))
        .unwrap_or_default();
    let card: Value = serde_json::from_str(&card).unwrap_or_default();
    let plan = card["plan"].as_str().unwrap_or_default();
    let at = written(db, row.at);
    let progress = row.progress.as_deref();
    let progress = progress.and_then(|told| serde_json::from_str::<Progress>(told).ok());
    let stands = match (row.status, progress) {
        (ProposalStatus::Failed, _) => {
            let why = why_not(error.as_deref().unwrap_or_default(), false);
            format!("could not be done at {at}: {why}")
        }
        (ProposalStatus::Approved, _) => format!("done at {at}"),
        (_, Some(Progress { done, of, what })) => format!("since {at}, {done} of {of} {what}"),
        _ if row.running => format!("since {at}"),
        _ => format!("runs at {at}"),
    };
    Ok(format!("#{} {} ({stands}): {plan}", row.id, row.name))
}

/// What the `reschedule` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RescheduleAsked {
    row: i64,
    at: String,
}

pub(crate) fn reschedule_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "row": {
                "type": "integer",
                "minimum": 1,
                "description": "The action's number, as scheduled gives it.",
            },
            "at": {
                "type": "string",
                "description": "The new time, in the workspace's time zone, such as \
                                2027-01-15 09:00.",
            },
        },
        "required": ["row", "at"],
        "additionalProperties": false,
    })
}

/// Moves an action that waits for its time.
pub(crate) async fn reschedule(shared: &Shared, db: &Database, given: Value) -> Said {
    let asked: RescheduleAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let at = match time_of(db, &asked.at) {
        Ok(at) => at,
        Err(why) => return Said::no(why),
    };
    match super::reschedule(shared, db, asked.row, at).await {
        Ok(moved) => match moved.outcome {
            Outcome::Done => {
                tracing::info!(
                    tool = "reschedule",
                    row = asked.row,
                    "the AI moved an action"
                );
                let at = written(db, at);
                Said::changed(format!("Row {} is set for {at} now.", asked.row))
            }
            Outcome::Failed(why) => Said::no(why),
        },
        Err(error) => broke(error),
    }
}
