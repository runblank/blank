//! How many people a business may still write to first. Meta allows only so many in a moving 24
//! hours, over all its numbers together.

use blank_db::{WhatsAppBy, WhatsAppNumber};
use blank_whatsapp::{Refusal, refusals::chats};

use super::{stands::Stands, whom::Whom};
use crate::whatsapp::functions::{Work, broke};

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
    let by = WhatsAppBy::Blank;
    let counted = async {
        let people = work.db.whatsapp_written_first(&whom.who()).await?.people;
        let left = i32::try_from(most.saturating_sub(people)).ok();
        for number in work.db.whatsapp_numbers(by).await? {
            let keep = move |row: &mut WhatsAppNumber| row.people_left_today = left;
            work.db
                .change_whatsapp_row(by, &[&number.name], keep)
                .await?;
        }
        anyhow::Ok(())
    };
    if let Err(error) = counted.await {
        tracing::warn!(reason = %format!("{error:#}"), "the people of today were not counted");
    }
}
