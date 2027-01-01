//! The templates, their results and their groups.

use blank_db::{Database, WhatsAppBy, WhatsAppTemplate, WhatsAppTemplateDay};
use blank_protocol::{
    Failure,
    whatsapp::{
        Compared, EditLock, ListOf, Moves, TemplateDay, TemplateFound, TemplateGroup, TemplateLine,
        TemplateOf, TemplatePage, TemplateResults, TemplateResultsOf, TemplateState, WhyNot,
    },
};
use blank_whatsapp::{Category, Charge, Template};
use jiff::{ToSpan, civil::Date};
use serde::Deserialize;
use serde_json::Value;

use super::{added_up, ahead, cost, failed, filled, find, listed, quality, whole};
use crate::{shared::Shared, whatsapp::prices::PriceList};

/// The seconds of a day.
const DAY: i64 = 24 * 60 * 60;

/// A part of the list of templates.
pub(in crate::whatsapp) async fn list(
    db: &Database,
    asked: ListOf,
) -> Result<TemplatePage, Failure> {
    let part = db.whatsapp_list::<WhatsAppTemplate>((), find(asked));
    let account = db.whatsapp_account(WhatsAppBy::Person);
    let account = account.await.map_err(failed)?;
    Ok(TemplatePage {
        list: listed(part.await.map_err(failed)?, line),
        most: whole(
            account
                .as_ref()
                .and_then(|account| account.templates_most)
                .unwrap_or_default(),
        ),
        read_at: account.and_then(|account| account.templates_copied_at),
    })
}

fn line(template: WhatsAppTemplate) -> TemplateLine {
    TemplateLine {
        category: category(&template.category),
        state: state(&template.state),
        quality: template.quality.as_deref().and_then(quality),
        name: template.name,
        language: template.language,
        text: template.text,
        delivered: whole(template.delivered),
        read: whole(template.read),
        edited_at: template.edited_at,
        used_at: template.used_at,
    }
}

fn state(state: &str) -> TemplateState {
    match state {
        "in review" => TemplateState::InReview,
        "active" => TemplateState::Active,
        "paused" => TemplateState::Paused,
        "disabled" => TemplateState::Disabled,
        "rejected" => TemplateState::Rejected,
        "archived" => TemplateState::Archived,
        _ => TemplateState::Draft,
    }
}

fn category(name: &str) -> Category {
    serde_json::from_value(name.into()).unwrap_or_default()
}

/// One template with everything that is known about it, when it is there.
pub(in crate::whatsapp) async fn one(
    shared: &Shared,
    db: &Database,
    asked: TemplateOf,
) -> Result<Option<TemplateFound>, Failure> {
    let key = [asked.name.as_str(), asked.language.as_str()];
    let found = db.whatsapp_row::<WhatsAppTemplate>(WhatsAppBy::Person, &key);
    let found = found.await.map_err(failed)?;
    let moved_from = found.as_ref().and_then(|found| found.moved_from.clone());
    let mut found = found.map(found_one);
    if let Some(found) = &mut found
        && let Some(moves) = &mut found.moves
        && let Some(prices) = PriceList::now(shared, db).await.map_err(failed)?
    {
        let each = |category| prices.at_home(Charge::Template(category));
        // Once it has moved, its category is the new one already.
        let before = match found.template.category {
            now if now == moves.to => moved_from.as_deref().and_then(Category::named),
            now => Some(now),
        };
        moves.price = before.and_then(each).zip(each(moves.to));
    }
    Ok(found)
}

fn found_one(found: WhatsAppTemplate) -> TemplateFound {
    let mut template: Template = filled(&found.content);
    template.category = category(&found.category);
    // A template that came from Meta may hold only its words yet.
    if template.body.is_empty() {
        template.body = found.text;
    }
    let moved = found.moves_to.as_deref().zip(found.moves_on);
    let moves = moved.map(|(to, on)| Moves {
        to: category(to),
        on,
        price: None,
    });
    let last_edit = found.edits.last().copied().unwrap_or(found.edited_at);
    let draft = found.edit.as_ref().map(|edit| Template {
        name: found.name.clone(),
        language: found.language.clone(),
        ..filled(edit)
    });
    // Only an active template has to wait for its next edit.
    let locked_until = ahead(found.editable_again_at).filter(|_| found.state == "active");
    TemplateFound {
        draft,
        template: Template {
            name: found.name,
            language: found.language,
            ..template
        },
        state: state(&found.state),
        state_at: found.state_at,
        quality: found.quality.as_deref().and_then(quality),
        why: found.why,
        sendable_again_at: found.sendable_again_at,
        // One edit is over after a day. What takes longer is the end of the edits of a month.
        edit_lock: locked_until.map(|until| EditLock {
            until,
            used_up: until > last_edit + DAY,
        }),
        moves,
        edited_at: found.edited_at,
        sent: whole(found.sent),
        delivered: whole(found.delivered),
        read: whole(found.read),
        tapped: whole(found.tapped),
        group: found.group_name,
    }
}

/// What became of the messages of one template in the last days.
pub(in crate::whatsapp) async fn results(
    db: &Database,
    asked: TemplateResultsOf,
) -> Result<TemplateResults, Failure> {
    let TemplateOf { name, language } = asked.template;
    let back = i64::from(asked.days.clamp(1, 366)) - 1;
    let now = db.now().await.map_err(failed)?;
    let last = Date::new(now.year as i16, now.month as i8, now.day as i8);
    let last = last.map_err(|error| failed(error.into()))?;
    let first = last.saturating_sub(back.days());
    let (since, until) = (first.to_string(), last.to_string());
    let by = WhatsAppBy::Person;
    let found = db.whatsapp_row::<WhatsAppTemplate>(by, &[&name, &language]);
    let found = found.await.map_err(failed)?;
    let known = db.whatsapp_template_days(&name, &language, (&since, &until));
    let known = known.await.map_err(failed)?;
    let failures = db.whatsapp_template_failures(&name, &language, &since);
    let currency = known.iter().rev().find_map(|day| day.currency.clone());
    // A day without messages is one too.
    let days = first.series(1.day()).take_while(|day| *day <= last);
    let days = days.map(|day| {
        let day = day.to_string();
        match known.iter().find(|known| known.day == day) {
            Some(known) => one_day(known),
            None => TemplateDay {
                day,
                ..TemplateDay::default()
            },
        }
    });
    Ok(TemplateResults {
        days: days.collect(),
        currency: currency.unwrap_or_default(),
        compared: found
            .and_then(|found| Compared::deserialize(Value::Object(found.compared?.0)).ok()),
        not_delivered: added_up(
            (failures.await.map_err(failed)?.into_iter())
                .map(|(number, count)| (why_not(number), whole(count))),
        ),
    })
}

fn one_day(day: &WhatsAppTemplateDay) -> TemplateDay {
    TemplateDay {
        cost: cost(day.cost, day.currency.as_deref().unwrap_or_default()).amount,
        day: day.day.clone(),
        sent: whole(day.sent),
        delivered: whole(day.delivered),
        read: whole(day.read),
        tapped: whole(day.tapped),
    }
}

/// Meta's number for why a message failed, as one of the few reasons a person is told.
fn why_not(number: Option<i32>) -> WhyNot {
    match number {
        Some(131026) => WhyNot::NotOnWhatsApp,
        Some(131049 | 130472) => WhyNot::HeldBack,
        Some(131050) => WhyNot::OffersStopped,
        Some(131066) => WhyNot::Price,
        _ => WhyNot::Other,
    }
}

/// Every group of templates.
pub(in crate::whatsapp) async fn groups(db: &Database) -> Result<Vec<TemplateGroup>, Failure> {
    let groups = db.whatsapp_template_groups(WhatsAppBy::Person);
    let groups = groups.await.map_err(failed)?;
    let groups = groups.into_iter().map(|(group, templates)| TemplateGroup {
        name: group.name,
        about: group.note,
        edited_at: group.edited_at,
        sent: templates.iter().map(|template| whole(template.sent)).sum(),
        delivered: templates
            .iter()
            .map(|template| whole(template.delivered))
            .sum(),
        read: templates.iter().map(|template| whole(template.read)).sum(),
        templates: templates
            .into_iter()
            .map(|template| {
                let delivered = whole(template.delivered);
                let (name, language) = (template.name, template.language);
                (TemplateOf { name, language }, delivered)
            })
            .collect(),
    });
    Ok(groups.collect())
}
