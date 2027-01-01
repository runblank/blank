//! Campaigns, and the people they did not reach.

use blank_core::Filter;
use blank_db::{
    Database, WhatsAppBy, WhatsAppCampaign, WhatsAppCampaignPerson, WhatsAppCampaigns,
    WhatsAppFind, WhatsAppMessage,
};
use blank_protocol::{
    Failure,
    whatsapp::{
        Campaign, CampaignLine, CampaignPeople, CampaignPeopleOf, CampaignPerson, CampaignState,
        CampaignTab, CampaignsOf, Listed, MetaChooses, OnWebsite, TemplateOf, WhyNot,
    },
};
use blank_whatsapp::{Content, SentTemplate};
use serde::Deserialize;
use serde_json::Value;

use super::{chats, cost, failed, find, listed, whole};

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
        .filter(|(state, _, _)| state != "left out")
        .map(|(_, reason, count)| (why_not(reason.as_deref()), whole(count)));
    let read = |object: &blank_db::StoredObject| Value::Object(object.0.clone());
    Ok(Some(Campaign {
        line: line(&campaign),
        state_at: campaign.state_at,
        message: first_message(db, &name).await?.map(Box::new),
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
    let first = WhatsAppFind {
        count: 1,
        ..WhatsAppFind::default()
    };
    let people = db.whatsapp_list::<WhatsAppCampaignPerson>(name.to_string(), first);
    let person = people.await.map_err(failed)?.rows.into_iter().next();
    let Some(id) = person.and_then(|person| person.message) else {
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
    let mut find = find(asked.list);
    find.find.filters.push(only("reason", &[reason(asked.why)]));
    let mut again = find.clone();
    let part = db.whatsapp_list::<WhatsAppCampaignPerson>(asked.campaign.clone(), find);
    let people = part.await.map_err(failed)?;
    // Only what Meta held back can be sent again, each a day after it was tried.
    again.find.filters.push(only("state", &["held"]));
    (again.from, again.count) = (0, 1);
    again.find.sort = Some(blank_core::SortBy {
        column: "try_again_at".to_string(),
        descending: false,
    });
    let again = db.whatsapp_list::<WhatsAppCampaignPerson>(asked.campaign, again);
    let again = again.await.map_err(failed)?;
    Ok(CampaignPeople {
        can_get_again: again.total,
        again_at: again.rows.first().and_then(|person| person.try_again_at),
        people: listed(people, |person| CampaignPerson {
            sent_again: !matches!(person.state.as_str(), "failed" | "held"),
            chat: person.chat.unwrap_or_default(),
            person: person.person,
            phone: person.phone,
        }),
    })
}

/// The word a reason is kept and counted by.
fn reason(why: WhyNot) -> &'static str {
    match why {
        WhyNot::NotOnWhatsApp => "not on WhatsApp",
        WhyNot::HeldBack => "held back",
        WhyNot::OffersStopped => "offers stopped",
        WhyNot::Price => "price",
        WhyNot::Other => "other",
    }
}

fn why_not(word: Option<&str>) -> WhyNot {
    let all = [
        WhyNot::NotOnWhatsApp,
        WhyNot::HeldBack,
        WhyNot::OffersStopped,
        WhyNot::Price,
    ];
    let known = all.into_iter().find(|why| word == Some(reason(*why)));
    known.unwrap_or(WhyNot::Other)
}
