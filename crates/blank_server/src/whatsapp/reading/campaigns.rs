//! Campaigns, and the people they did not reach.

use blank_core::Filter;
use blank_db::{
    Database, WhatsAppBy, WhatsAppCampaign, WhatsAppCampaignPerson, WhatsAppCampaigns,
    WhatsAppMessage,
};
use blank_protocol::{
    Failure,
    whatsapp::{
        Campaign, CampaignLine, CampaignPeople, CampaignPeopleOf, CampaignPerson, CampaignState,
        CampaignTab, CampaignsOf, Listed, MetaChooses, OnWebsite, TemplateOf, WhyNot,
    },
};
use blank_whatsapp::{
    Content, SentTemplate,
    failures::{CampaignTrouble, Effect},
};
use serde::Deserialize;
use serde_json::Value;

use super::{chats, cost, failed, find, listed, whole};
use crate::{shared::Shared, whatsapp::campaigns};

/// A part of the list of campaigns.
pub(in crate::whatsapp) async fn list(
    db: &Database,
    asked: CampaignsOf,
) -> Result<Listed<CampaignLine>, Failure> {
    let of = match asked.tab {
        CampaignTab::All => WhatsAppCampaigns::All,
        CampaignTab::Scheduled => WhatsAppCampaigns::Scheduled,
        CampaignTab::Sent => WhatsAppCampaigns::Sent,
        CampaignTab::Drafts => WhatsAppCampaigns::Drafts,
    };
    let part = db.whatsapp_list::<WhatsAppCampaign>(of, find(asked.list));
    Ok(listed(part.await.map_err(failed)?, |campaign| {
        line(&campaign)
    }))
}

fn only(column: &str, keep: &[&str]) -> Filter {
    Filter {
        column: column.to_string(),
        keep: keep.iter().map(|value| value.to_string()).collect(),
        from: None,
        to: None,
    }
}

fn line(campaign: &WhatsAppCampaign) -> CampaignLine {
    let template = campaign.template.clone().zip(campaign.language.clone());
    let trouble = campaign.why.as_deref().and_then(CampaignTrouble::of);
    CampaignLine {
        name: campaign.name.clone(),
        state: state(&campaign.state),
        template: template.map(|(name, language)| TemplateOf { name, language }),
        audience: campaign.list.clone(),
        number: campaign.number.clone(),
        people: whole(campaign.people),
        sent: whole(campaign.sent),
        delivered: whole(campaign.delivered),
        read: whole(campaign.read),
        replied: whole(campaign.replied),
        failed: whole(campaign.failed),
        at: campaign.goes_out_at,
        by_meta: campaign.meta_chooses.is_some(),
        is_slow: trouble.is_some_and(|trouble| trouble.effect == Effect::Slower),
    }
}

fn state(state: &str) -> CampaignState {
    match state {
        "scheduled" => CampaignState::Scheduled,
        "sending" => CampaignState::Sending,
        "held" => CampaignState::Held,
        "stopped" => CampaignState::Stopped,
        "paused" => CampaignState::Paused,
        "finished" => CampaignState::Finished,
        "in review" => CampaignState::InReview,
        "rejected" => CampaignState::Rejected,
        _ => CampaignState::Draft,
    }
}

/// One campaign by its name, when it is there.
pub(in crate::whatsapp) async fn one(
    shared: &Shared,
    db: &Database,
    name: String,
) -> Result<Option<Campaign>, Failure> {
    let campaign = db.whatsapp_row::<WhatsAppCampaign>(WhatsAppBy::Person, &[&name]);
    let Some(campaign) = campaign.await.map_err(failed)? else {
        return Ok(None);
    };
    let reasons = db.whatsapp_campaign_reasons(&name).await.map_err(failed)?;
    let not_delivered = reasons
        .into_iter()
        .map(|(state, reason, count)| (state, why_not(reason.as_deref()), whole(count)))
        // Whoever Meta holds may still get it. Who was left out is known from the start, but
        // for those whose turn came too late.
        .filter(|(state, why, _)| state == "failed" || *why == WhyNot::OfferEnded)
        .map(|(_, why, count)| (why, count));
    let mut message = first_message(db, &name).await?;
    if message.is_none() && matches!(campaign.state.as_str(), "draft" | "scheduled") {
        let first = campaigns::first_message(shared, db, &campaign).await;
        message = first.map_err(failed)?;
    }
    let audience = campaigns::saved(db, &campaign).await.map_err(failed)?;
    let read = |object: &blank_db::StoredObject| Value::Object(object.0.clone());
    Ok(Some(Campaign {
        line: line(&campaign),
        state_at: campaign.state_at,
        planned_at: campaign.planned_at,
        audience: audience.map(Box::new),
        message: message.map(Box::new),
        tapped: whole(campaign.tapped),
        cost: campaign
            .currency
            .as_deref()
            .map(|currency| cost(campaign.cost, currency)),
        not_delivered: super::added_up(not_delivered),
        website: (campaign.website.as_ref())
            .and_then(|website| OnWebsite::deserialize(read(website)).ok()),
        meta_chooses: (campaign.meta_chooses.as_ref())
            .and_then(|chooses| MetaChooses::deserialize(read(chooses)).ok()),
        why: campaign.why,
    }))
}

/// How the message looked for the first person who got one.
async fn first_message(db: &Database, name: &str) -> Result<Option<SentTemplate>, Failure> {
    let Some(id) = db.whatsapp_campaign_first(name).await.map_err(failed)? else {
        return Ok(None);
    };
    let message = db.whatsapp_row::<WhatsAppMessage>(WhatsAppBy::Person, &[&id]);
    let message = message.await.map_err(failed)?;
    Ok(message.and_then(|message| match chats::content(&message) {
        Content::Template(sent) => Some(*sent),
        _ => None,
    }))
}

/// A part of the people a campaign did not reach for one reason.
pub(in crate::whatsapp) async fn people(
    db: &Database,
    asked: CampaignPeopleOf,
) -> Result<CampaignPeople, Failure> {
    let (name, why) = (asked.campaign, word(asked.why));
    let mut find = find(asked.list);
    find.find.filters.push(only("reason", &[&why]));
    let people = db.whatsapp_list::<WhatsAppCampaignPerson>(name.clone(), find);
    let people = people.await.map_err(failed)?;
    let (again, again_at) = (db.whatsapp_campaign_again(&name, &why).await).map_err(failed)?;
    Ok(CampaignPeople {
        can_get_again: whole(again),
        again_at,
        people: listed(people, |person| CampaignPerson {
            sent_again: person.state != "failed",
            chat: person.chat.unwrap_or_default(),
            message: person.message,
            person: person.person,
            phone: person.phone,
        }),
    })
}

/// The word a reason is kept and counted by, which is its own.
fn word(why: WhyNot) -> String {
    let word = serde_json::to_value(why).unwrap_or_default();
    word.as_str().unwrap_or_default().to_string()
}

fn why_not(word: Option<&str>) -> WhyNot {
    let why = word.map(|word| WhyNot::deserialize(Value::from(word)));
    why.and_then(Result::ok).unwrap_or(WhyNot::Other)
}
