//! A campaign that stands still, with its reason and since when, until somebody lets it go on.

use std::sync::Arc;

use blank_db::{Database, WhatsAppCampaign};
use blank_protocol::whatsapp::Part;

use crate::{
    shared::Shared,
    whatsapp::{news, send::Stands},
};

/// Meta took no more of it, so it stands still until somebody sends the rest. Only when it was
/// too many people for its number it goes on by itself, and then this gives true: the number
/// has to rest for a while.
pub(super) async fn refused(
    shared: &Arc<Shared>,
    db: &Database,
    campaign: &WhatsAppCampaign,
    stands: &Stands,
    why: &str,
) -> anyhow::Result<bool> {
    let adds_money = stands
        .account
        .as_ref()
        .and_then(|account| account.pays_by.as_deref())
        == Some("money added");
    let called = match why {
        "too_many_people" => {
            db.whatsapp_turns_back(&campaign.name).await?;
            stands_now(shared, db, campaign, "sending").await?;
            return Ok(true);
        }
        "template_paused" => "TEMPLATE_PAUSED",
        "template_disabled" => "TEMPLATE_DISABLED",
        "no_money" if adds_money => "ACCOUNT_PREPAY_LIMIT_REACHED",
        "no_money" => "NO_PAYMENT_SETUP",
        _ => "WABA_DISABLED",
    };
    stop(shared, db, campaign, Some(called)).await?;
    Ok(false)
}

/// Makes a campaign stand still, and lets everybody wait who hasn't got it.
pub(super) async fn stop(
    shared: &Arc<Shared>,
    db: &Database,
    campaign: &WhatsAppCampaign,
    why: Option<&str>,
) -> anyhow::Result<()> {
    if campaign.state == "stopped" {
        // The last ones that were on their way when it stopped.
        db.whatsapp_turns_back(&campaign.name).await?;
    } else {
        db.stop_whatsapp_campaign(&campaign.name, why).await?;
        tracing::info!(why, "a WhatsApp campaign stands still");
    }
    news::changed(shared, &[Part::Campaigns, Part::Standing], None);
    Ok(())
}

/// Keeps how a campaign stands that goes out.
pub(super) async fn stands_now(
    shared: &Arc<Shared>,
    db: &Database,
    campaign: &WhatsAppCampaign,
    state: &str,
) -> anyhow::Result<()> {
    if campaign.state != state && db.whatsapp_campaign_stands(&campaign.name, state).await? {
        news::changed(shared, &[Part::Campaigns, Part::Standing], None);
    }
    Ok(())
}
