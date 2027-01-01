//! News that Meta has to be asked about before it can be taken in, such as news about an
//! account or a template. It goes beside everything else, so nobody's messages wait for it.

use std::sync::Arc;

use blank_db::{Database, WhatsAppEvent};
use blank_whatsapp::{
    ACCOUNT_FIELDS, AccountNews, FLOW_FIELD, FlowNews, OFFER_FIELD, PAYMENT_FIELD,
    PaymentAccountNews, TEMPLATE_FIELDS, TemplateNews, events::Change, read_as_offer,
};

use super::{Why, again, keep};
use crate::{
    shared::Shared,
    whatsapp::{account::without_template, account_news, flows, payments, templates::told},
};

/// How long it may take until it is tried again, in seconds.
const TAKES: u32 = 10 * 60;

/// Whether what Meta tells under this name goes beside the rest.
pub(super) fn goes(field: &str) -> bool {
    ACCOUNT_FIELDS.contains(&field)
        || TEMPLATE_FIELDS.contains(&field)
        || [FLOW_FIELD, OFFER_FIELD, PAYMENT_FIELD].contains(&field)
}

/// Takes in an event that holds nothing else. The event stays until that is done.
pub(super) async fn work(
    shared: &Arc<Shared>,
    db: &Database,
    event: &WhatsAppEvent,
) -> anyhow::Result<()> {
    let why = "it is being taken in";
    db.whatsapp_event_failed(event.place, event.body.clone(), why, TAKES)
        .await?;
    let (shared, db, event) = (shared.clone(), db.clone(), event.clone());
    tokio::spawn(async move {
        let mut left = Vec::new();
        for change in Change::all(&event.body).unwrap_or_default() {
            if let Err(why) = hear(&shared, &change).await {
                left.push((again(&change, change.whole.clone()), why));
            }
        }
        let kept = match keep(&db, &event, left).await {
            Ok(true) => db.whatsapp_events_done(vec![event.place]).await,
            kept => kept.map(drop),
        };
        if let Err(error) = kept {
            tracing::warn!(reason = %error.root_cause(), "news from Meta stays");
        }
        shared.whatsapp.came.notify_one();
    });
    Ok(())
}

/// Takes in one piece of news, by what it is about.
async fn hear(shared: &Arc<Shared>, change: &Change<'_>) -> Result<(), Why> {
    let heard = if change.field == OFFER_FIELD {
        let Some(template) = read_as_offer(change.whole) else {
            return Ok(());
        };
        match without_template::read_as_offer(shared, &template).await {
            Ok(false) => return Err(Why::NotHere),
            read => read.map(drop),
        }
    } else if TEMPLATE_FIELDS.contains(&change.field) {
        let news = TemplateNews::read(change.entry, change.whole).ok_or(Why::Unread)?;
        told::hear(shared, news).await
    } else if change.field == FLOW_FIELD {
        let news = FlowNews::read(change.entry, change.whole).ok_or(Why::Unread)?;
        flows::copy::hear(shared, news).await
    } else if change.field == PAYMENT_FIELD {
        PaymentAccountNews::read(change.entry, change.whole).ok_or(Why::Unread)?;
        payments::accounts::copy(shared).await
    } else {
        let news = AccountNews::read(change.entry, change.whole).ok_or(Why::Unread)?;
        account_news::hear(shared, news).await
    };
    heard.map_err(|_| Why::Failed)
}
