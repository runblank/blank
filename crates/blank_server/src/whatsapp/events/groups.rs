//! What Meta tells about groups: that one is made, changed, closed or deleted, and who joins
//! and leaves.

use std::sync::Arc;

use blank_db::Database;
use blank_whatsapp::events::{Change, GroupCame};
use serde_json::{Value, json};

use super::{Left, Why, number};
use crate::{shared::Shared, whatsapp::groups};

/// The list in a change, by Meta's name.
const GROUPS: &str = "groups";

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
    let mut left = Vec::new();
    let all = change.value()[GROUPS].as_array();
    for whole in all.into_iter().flatten() {
        let why = match GroupCame::read(whole) {
            None => Some(Why::Unread),
            Some(came) => match groups::came(shared, db, &number, came).await {
                Ok(true) => None,
                Ok(false) => Some(Why::NotHere),
                Err(error) => {
                    let reason = error.root_cause().to_string();
                    tracing::warn!(reason, "what Meta told about a group stays");
                    Some(Why::Failed)
                }
            },
        };
        left.extend(why.map(|why| (rest(change, whole), why)));
    }
    Ok(left)
}

/// A change with only this one thing in it.
fn rest(change: &Change<'_>, whole: &Value) -> Value {
    let mut value = change.value().clone();
    value[GROUPS] = json!([whole]);
    json!({ "field": change.field, "value": value })
}
