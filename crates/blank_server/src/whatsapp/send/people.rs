//! How many people a business may still write to first. Meta allows only so many in a moving 24
//! hours, over all its numbers together.

use std::sync::Arc;

use blank_db::{Database, WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{Refusal, refusals::chats};

use super::{stands::Stands, whom::Whom};
use crate::{
    shared::Shared,
    whatsapp::{
        functions::{Work, broke},
        news,
    },
};

/// Whether they would be one too many. Nobody counts who wrote within the last 24 hours.
pub(super) async fn too_many_people(
    work: &Work,
    stands: &Stands,
    whom: &Whom,
) -> Result<Option<Refusal>, Vec<Refusal>> {
    let Some(most) = most_people(&whom.number) else {
        return Ok(None);
    };
    if whom.chat.is_group || stands.open(&whom.chat) {
        return Ok(None);
    }
    let first = work.db.whatsapp_written_first(&whom.who()).await;
    let first = first.map_err(broke)?;
    let full = first.people >= most && !first.among;
    Ok(full.then(|| chats::people_a_day(most.into())))
}

fn most_people(number: &WhatsAppNumber) -> Option<u32> {
    number.people_a_day.and_then(|most| most.try_into().ok())
}

/// Keeps on every number how many people are left for today.
pub(super) async fn count_people(work: &Work, whom: &Whom) {
    let Some(most) = most_people(&whom.number) else {
        return;
    };
    let counted = async {
        let people = work.db.whatsapp_written_first(&whom.who()).await?.people;
        people_left(&work.db, most.saturating_sub(people)).await
    };
    if let Err(error) = counted.await {
        tracing::warn!(reason = %format!("{error:#}"), "the people of today were not counted");
    }
}

/// Keeps on every number how many people are left.
pub(in crate::whatsapp) async fn people_left(db: &Database, left: u32) -> anyhow::Result<()> {
    let (by, left) = (WhatsAppBy::Blank, i32::try_from(left).ok());
    for number in db.whatsapp_numbers(by).await? {
        let keep = move |row: &mut WhatsAppNumber| row.people_left_today = left;
        db.change_whatsapp_row(by, &[&number.name], keep).await?;
    }
    Ok(())
}

/// Counts again how many people are left, which is more from hour to hour without anybody
/// doing something.
pub(in crate::whatsapp) async fn count_again(
    shared: &Arc<Shared>,
    db: &Database,
) -> anyhow::Result<()> {
    let numbers = db.whatsapp_numbers(WhatsAppBy::Blank).await?;
    let Some(most) = numbers.iter().find_map(most_people) else {
        return Ok(());
    };
    let people = db.whatsapp_written_first("").await?.people;
    let left = most.saturating_sub(people);
    let says = |number: &WhatsAppNumber| number.people_left_today == i32::try_from(left).ok();
    if !numbers.iter().all(says) {
        people_left(db, left).await?;
        news::changed(shared, &[Part::Standing], None);
    }
    Ok(())
}
