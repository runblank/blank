//! What Meta tells about calls: that one rings, that it is over, and what was kept of it.

use std::sync::Arc;

use blank_db::Database;
use blank_whatsapp::events::{CallCame, Change};
use serde_json::{Value, json};

use super::{Left, Why, number, reports};
use crate::{shared::Shared, whatsapp::calls};

/// The lists in a change, by Meta's names.
const CALLS: &str = "calls";
const STATUSES: &str = "statuses";

pub(super) async fn take(
    shared: &Arc<Shared>,
    db: &Database,
    change: &Change<'_>,
) -> anyhow::Result<Left> {
    let Some(id) = change.number() else {
        return Ok(vec![(change.whole.clone(), Why::Unread)]);
    };
    let Some(number) = number(db, id).await? else {
        return Ok(vec![(change.whole.clone(), Why::NotHere)]);
    };
    let value = change.value();
    let mut left = Vec::new();
    for list in [CALLS, STATUSES] {
        for whole in value[list].as_array().into_iter().flatten() {
            let came = match list {
                CALLS => CallCame::read(value, whole),
                _ => CallCame::of_status(value, whole),
            };
            let why = match came {
                None => Some(Why::Unread),
                Some(mut came) => {
                    let who = came.who.take().map(|who| reports::with(&number, who));
                    match calls::came(shared, db, who, came).await {
                        Ok(true) => None,
                        Ok(false) => Some(Why::NotHere),
                        Err(error) => {
                            let reason = error.root_cause().to_string();
                            tracing::warn!(reason, "what Meta told about a call stays");
                            Some(Why::Failed)
                        }
                    }
                }
            };
            left.extend(why.map(|why| (rest(change, list, whole), why)));
        }
    }
    Ok(left)
}

/// A change with only this one thing in it.
fn rest(change: &Change<'_>, list: &str, whole: &Value) -> Value {
    let mut value = change.value().clone();
    if let Some(value) = value.as_object_mut() {
        value.remove(CALLS);
        value.remove(STATUSES);
    }
    value[list] = json!([whole]);
    json!({ "field": change.field, "value": value })
}
