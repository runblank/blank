//! News that can't be kept. Everything else goes on without it: it is found among what came
//! together with it, tried a few more times, and then set aside until the server starts again.

use std::sync::Arc;

use blank_db::{Database, WhatsAppEvent};
use blank_whatsapp::events::Change;
use serde_json::{Value, json};

use super::{Left, Why, take};
use crate::shared::Shared;

/// How long it rests after each time, in seconds. After the last of them it is set aside.
const RESTS: [u32; 4] = [5, 60, 10 * 60, 60 * 60];

/// The list that says who the others are about.
const WHO: &str = "contacts";

/// Takes in one change. When something in it can't be kept, each thing is taken in by itself.
/// Fails only when the database isn't there.
pub(super) async fn take_all(
    shared: &Arc<Shared>,
    db: &Database,
    change: &Change<'_>,
) -> anyhow::Result<Left> {
    let error = match take(shared, db, change).await {
        Ok(left) => return Ok(left),
        Err(error) => error,
    };
    // Without the database nothing can be kept, and that says nothing about this.
    db.whatsapp_events_next(false).await?;
    let single = one_by_one(change);
    if single.len() < 2 {
        let why = Why::Refused(error.root_cause().to_string());
        return Ok(vec![(change.whole.clone(), why)]);
    }
    let mut left = Vec::new();
    for whole in &single {
        let change = Change { whole, ..*change };
        left.extend(Box::pin(take_all(shared, db, &change)).await?);
    }
    Ok(left)
}

/// Each thing in the lists of a change, as a change of its own.
fn one_by_one(change: &Change<'_>) -> Vec<Value> {
    let Some(holds) = change.value().as_object() else {
        return Vec::new();
    };
    let is_list = |name: &str, value: &Value| name != WHO && value.is_array();
    let mut around = holds.clone();
    around.retain(|name, value| !is_list(name, value));
    let lists = holds.iter().filter(|(name, value)| is_list(name, value));
    let things = lists.flat_map(|(name, list)| {
        let list = list.as_array().into_iter().flatten();
        list.map(move |thing| (name, thing))
    });
    let single = things.map(|(name, thing)| {
        let mut value = around.clone();
        value.insert(name.clone(), json!([thing]));
        json!({ "field": change.field, "value": value })
    });
    single.collect()
}

/// What could not be kept, and the rest of what is left.
pub(super) fn apart(left: Left) -> (Left, Left) {
    left.into_iter()
        .partition(|(_, why)| matches!(why, Why::Refused(_)))
}

/// Puts off what of an event could not be kept, or sets it aside after a few times. It has the
/// place of the event when nothing else of it is left, and otherwise gets one of its own. Gives
/// whether the place of the event is still needed for it.
pub(super) async fn put_off(
    db: &Database,
    event: &WhatsAppEvent,
    refused: Left,
    alone: bool,
) -> anyhow::Result<bool> {
    let Some((_, why)) = refused.first() else {
        return Ok(false);
    };
    let reason = match why {
        Why::Refused(reason) => reason.clone(),
        other => other.words().to_string(),
    };
    let why = why.words();
    let entries: Vec<Value> = refused.into_iter().map(|(entry, _)| entry).collect();
    let rest = json!({ "entry": entries });
    let place = match alone {
        true => event.place,
        false => db.whatsapp_event_came(rest.clone()).await?,
    };
    let times = usize::try_from(event.refused).unwrap_or_default();
    let again = RESTS.get(times).copied();
    db.whatsapp_event_refused(place, rest, why, again).await?;
    match again {
        Some(_) => tracing::warn!(reason, "something Meta sent could not be kept"),
        None => tracing::error!(
            place,
            reason,
            "something Meta sent can't be kept and was set aside until the server starts again"
        ),
    }
    Ok(alone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_thing_stands_by_itself_with_who_it_is_about() {
        let value = json!({
            "metadata": { "phone_number_id": "1" },
            "contacts": [{ "wa_id": "91" }, { "wa_id": "92" }],
            "messages": [{ "id": "a" }],
            "statuses": [{ "id": "b" }, { "id": "c" }],
        });
        let event = json!({ "entry": [{ "changes": [{ "field": "messages", "value": value }] }] });
        let all = Change::all(&event).unwrap();
        let single = one_by_one(&all[0]);
        let ids: Vec<_> = single
            .iter()
            .map(|one| {
                let value = &one["value"];
                assert_eq!(value["contacts"].as_array().unwrap().len(), 2);
                assert_eq!(value["metadata"]["phone_number_id"], "1");
                let of = |list: &str| value[list][0]["id"].as_str().map(str::to_string);
                (of("messages"), of("statuses"))
            })
            .collect();
        let id = |id: &str| Some(id.to_string());
        assert_eq!(ids, [(id("a"), None), (None, id("b")), (None, id("c"))]);
    }
}
