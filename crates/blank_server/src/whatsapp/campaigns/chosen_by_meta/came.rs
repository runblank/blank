//! The messages that Meta sent by itself to people of a campaign. Blank hears of each only
//! afterwards, and then it stands in their chat like every other.

use std::collections::BTreeMap;

use blank_db::{Database, WhatsAppBy, WhatsAppCampaign, WhatsAppSentByMeta, WhatsAppTemplate};
use blank_whatsapp::{Clock, events::Status};
use serde_json::Value;

use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{campaigns::values::Writes, send::Stands},
};

/// Writes the messages that the statuses in `value` are about and that aren't here yet. What
/// the statuses say is taken in like that of every other message.
pub(in crate::whatsapp) async fn were_chosen(
    shared: &Shared,
    db: &Database,
    value: &Value,
) -> anyhow::Result<()> {
    let mut all: BTreeMap<String, Vec<WhatsAppSentByMeta>> = BTreeMap::new();
    for status in value["statuses"].as_array().into_iter().flatten() {
        let Some(status) = Status::read(value, status) else {
            continue;
        };
        let phone = status.who.and_then(|who| who.phone);
        if let (Some(template), Some(phone)) = (status.chosen_by, phone) {
            all.entry(template).or_default().push(WhatsAppSentByMeta {
                meta_id: status.message,
                phone,
                at: status.at,
            });
        }
    }
    for (template, sent) in all {
        let sent = db.whatsapp_not_written(sent).await?;
        let by = WhatsAppBy::Blank;
        let campaign = db.whatsapp_row_of_meta::<WhatsAppCampaign>(by, &template);
        let (false, Some(campaign)) = (sent.is_empty(), campaign.await?) else {
            continue;
        };
        let key = [&campaign.template, &campaign.language];
        let key = key.map(|part| part.as_deref().unwrap_or_default());
        let Some(template) = db.whatsapp_row::<WhatsAppTemplate>(by, &key).await? else {
            continue;
        };
        let stands = Stands {
            account: db.whatsapp_account(by).await?,
            clock: Clock::of(Some(db.time_zone())),
            now: unix_secs() as i64,
        };
        let writes = Writes::new(db, &campaign, &template, &stands).await?;
        let write = move |turn: &_| writes.message(turn).ok();
        db.whatsapp_were_chosen(&campaign.name, &campaign.number, sent, write)
            .await?;
        if campaign.started_at.is_none() {
            // It goes out, and Meta says that nowhere else by itself.
            shared.whatsapp.at_meta.wake(&campaign.name);
        }
    }
    Ok(())
}
