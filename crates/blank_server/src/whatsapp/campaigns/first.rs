//! How the message of a campaign looks that nobody has got yet.

use std::collections::BTreeMap;

use blank_db::{Database, WhatsAppAudiencePage, WhatsAppBy, WhatsAppCampaign};
use blank_whatsapp::{Clock, SentTemplate};

use super::{audience::Asked, values::Writes};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::send::Stands,
};

/// The message of the first person in its list. Nothing while something of it is missing.
pub(in crate::whatsapp) async fn first_message(
    shared: &Shared,
    db: &Database,
    campaign: &WhatsAppCampaign,
) -> anyhow::Result<Option<SentTemplate>> {
    let Ok((asked, template)) = Asked::of_row(db, campaign).await? else {
        return Ok(None);
    };
    let page = WhatsAppAudiencePage {
        count: 1,
        ..WhatsAppAudiencePage::default()
    };
    let Some(reach) = asked.reach(shared, db, page).await? else {
        return Ok(None);
    };
    let Some(first) = reach.found.rows.into_iter().next() else {
        return Ok(None);
    };
    let mut values = asked.texts();
    let row: BTreeMap<String, String> = first.values.into_iter().collect();
    for (key, column) in asked.columns() {
        values.extend(row.get(&column).map(|cell| (key, cell.clone())));
    }
    let own = shared.database();
    let own = own.as_ref().unwrap_or(db);
    let stands = Stands {
        account: own.whatsapp_account(WhatsAppBy::Blank).await?,
        clock: Clock::of(Some(db.time_zone())),
        now: unix_secs() as i64,
    };
    let writes = Writes::new(own, campaign, &template, &stands).await?;
    Ok(writes.sent(&values, &first.phone))
}
