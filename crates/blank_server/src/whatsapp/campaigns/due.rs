//! A scheduled campaign whose time has come, also while nobody has Blank open.

use std::sync::Arc;

use anyhow::Context;
use blank_db::{Database, WhatsAppCampaign};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::refusals::ONE_DAY;

use super::{
    ready::{Ready, called},
    stops::stop,
};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        functions::{By, Work},
        news,
        send::Stands,
    },
};

/// Lets one begin whose time has come, as the person who started it. When something stops it,
/// it stands still until somebody starts it again.
pub(super) async fn begin(
    shared: &Arc<Shared>,
    db: &Database,
    campaign: &WhatsAppCampaign,
) -> anyhow::Result<()> {
    let now = unix_secs() as i64;
    // Nobody expects a message that is days late.
    let late = campaign.goes_out_at.is_some_and(|at| now - at > ONE_DAY);
    let login = campaign.login.as_deref().unwrap_or_default();
    if late || !is_there(shared, db, login).await? {
        return stop(shared, db, campaign, None).await;
    }
    let person = shared.person_for(login, None, None).await?;
    let work = Work {
        shared: shared.clone(),
        db: person.database().context("the workspace of a person")?,
        person,
        by: By::Hand,
    };
    if !work
        .db
        .whatsapp_allows("whatsapp.campaigns", "UPDATE")
        .await?
    {
        return stop(shared, db, campaign, None).await;
    }
    let broke = |_| anyhow::anyhow!("a campaign that is due could not be looked at");
    let stands = Stands::now(&work).await.map_err(broke)?;
    let ready = Ready::look(&work, &stands, campaign).await.map_err(broke)?;
    let stops = match &ready {
        Err(_) => Some(None),
        Ok(ready) if !ready.wrong.is_empty() => Some(None),
        Ok(ready) => match ready.troubles.first() {
            Some((stops, _)) => Some(called(*stops)),
            None => ready.files(&work).await?.map(|_| None),
        },
    };
    match (stops, ready) {
        (None, Ok(ready)) => {
            ready.begin(&work, &campaign.name).await?;
            news::changed(shared, &[Part::Campaigns, Part::Standing], None);
            Ok(())
        }
        (stops, _) => stop(shared, db, campaign, stops.flatten()).await,
    }
}

/// Whether this person still works here.
async fn is_there(shared: &Shared, db: &Database, login: &str) -> anyhow::Result<bool> {
    if !shared.on_machine() {
        return Ok(true);
    }
    let standings = db.standings(&[login.to_string()]).await?;
    Ok(standings.first().is_some_and(|person| person.can_login))
}
