//! How the message of a campaign looks that nobody has got yet.

use std::collections::BTreeMap;

use blank_db::{Database, WhatsAppAudiencePage, WhatsAppBy, WhatsAppCampaign};
use blank_whatsapp::SentTemplate;

use super::{audience::Asked, values::Writes};
use crate::{shared::Shared, whatsapp::send::Stands};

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
    let (columns, exact) = asked.columns();
    for (columns, row) in [(columns, first.values), (exact, first.exact)] {
        let row: BTreeMap<String, String> = row.into_iter().collect();
        let of_row = |(key, column)| Some((key, row.get(&column)?.clone()));
        values.extend(columns.into_iter().filter_map(of_row));
    }
    let own = shared.database();
    let own = own.as_ref().unwrap_or(db);
    let stands = Stands::read(own, WhatsAppBy::Blank).await?;
    let writes = Writes::new(own, campaign, &template, &stands).await?;
    Ok(writes.sent(&values, &first.phone))
}
