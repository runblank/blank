//! Sends one approved template to one person or one group.

use blank_core::Filter;
use blank_db::{WhatsAppFind, WhatsAppMember, WhatsAppTemplate};
use blank_whatsapp::{
    Charge, Content, Money, Refusal, SendTemplate, SentTemplateTo, Template, TemplateKind,
    refusals::chats, rules::address::is_us_phone,
};
use serde_json::{Value, json};

use super::{
    people::{count_people, too_many_people},
    put,
    stands::{ANOTHER, Stands},
    values::fill,
    whom::Whom,
};
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work, broke, nothing_stops},
    prices::{PriceList, country},
    templates::file,
};

pub(in crate::whatsapp) async fn send_template(
    work: &Work,
    with: SendTemplate,
    step: Step,
) -> Answer<SendTemplate> {
    let whom = Whom::find(work, &with.to, with.from.as_deref()).await?;
    let stands = Stands::now(work).await?;
    let (row, mut template) = find(work, (&with.template, with.language.as_deref())).await?;
    if step == Step::Do {
        // One that was made somewhere else may not have its files here yet.
        let here = file::here(&work.shared, &work.db, &row).await;
        template = here.map_err(broke)?;
    }
    let mark = put::mark(&whom, &(&row.name, &row.language, &with.values));
    let mut found = stands.in_the_way(&whom);
    found.extend(wrong_template(&stands, &whom, &row, &template));
    found.extend(too_many_people(work, &stands, &whom).await?);
    found.extend(work.shared.whatsapp.sent.knows(work, mark));
    let sent = match fill(work, &stands, &whom, &template, with.values).await {
        Ok(sent) => sent,
        Err(wrong) => {
            found.extend(wrong);
            return Err(found);
        }
    };
    let warned = nothing_stops(found)?;
    let cost = cost(work, &stands, &whom, &template).await?;
    if step == Step::Check {
        let would = json!({
            "to": whom.name(),
            "number": whom.number.name,
            "messages": [Content::Template(Box::new(sent))],
            "cost": cost,
        });
        return Ok((Came::Would(would), warned));
    }

    work.shared.whatsapp.sent.take(work, mark)?;
    let content = Content::Template(Box::new(sent));
    let rows = put::put(work, &whom, vec![content], |message| {
        message.template = Some(row.name.clone());
        message.language = Some(row.language.clone());
    });
    let rows = rows
        .await
        .inspect_err(|_| work.shared.whatsapp.sent.forget(work, mark))?;
    count_people(work, &whom).await;
    let Some(first) = rows.into_iter().next() else {
        return Err(broke(anyhow::anyhow!("a message that was added")));
    };
    let (message, more) = put::stands(work, first).await?;
    let gives = SentTemplateTo {
        to: whom.name(),
        message: message.id,
        state: message.state.unwrap_or_default(),
        cost,
    };
    Ok((Came::Done(gives), warned.into_iter().chain(more).collect()))
}

/// The template by its name, and by its language when it has several.
pub(in crate::whatsapp) async fn find(
    work: &Work,
    (name, language): (&str, Option<&str>),
) -> Result<(WhatsAppTemplate, Template), Vec<Refusal>> {
    let mut find = WhatsAppFind {
        count: 200,
        ..WhatsAppFind::default()
    };
    find.find.filters.push(Filter {
        column: "name".to_string(),
        keep: vec![name.to_string()],
        from: None,
        to: None,
    });
    let found = work.db.whatsapp_list::<WhatsAppTemplate>((), find).await;
    let mut rows = found.map_err(broke)?.rows;
    if rows.is_empty() {
        let why = "There is no template with this name.";
        return Err(vec![Refusal::at("template", why).next(ANOTHER)]);
    }
    let languages: Vec<String> = rows.iter().map(|row| row.language.clone()).collect();
    if let Some(language) = language {
        rows.retain(|row| row.language == language);
    }
    let (Some(row), true) = (rows.pop(), rows.is_empty()) else {
        let why = format!("language is one of {}.", languages.join(", "));
        return Err(vec![Refusal::at("language", why)]);
    };
    let template = serde_json::from_value(Value::Object(row.content.0.clone()));
    let template = template.map_err(|error| broke(error.into()))?;
    Ok((row, template))
}

/// Why a template that is filled in already can't go to them now.
pub(super) async fn in_the_way(
    work: &Work,
    stands: &Stands,
    whom: &Whom,
    which: (&str, Option<&str>),
) -> Result<Vec<Refusal>, Vec<Refusal>> {
    let (row, template) = find(work, which).await?;
    let mut wrong = wrong_template(stands, whom, &row, &template);
    wrong.extend(too_many_people(work, stands, whom).await?);
    Ok(wrong)
}

/// Why this template can't go to them now.
fn wrong_template(
    stands: &Stands,
    whom: &Whom,
    row: &WhatsAppTemplate,
    template: &Template,
) -> Vec<Refusal> {
    let found = stands.of_template(row).into_iter();
    let mut wrong: Vec<Refusal> = found.map(|(_, why)| why).collect();
    if row.category == "Marketing" {
        if whom.chat.offers_stopped_at.is_some() {
            wrong.push(chats::stopped_offers());
        }
        if whom.chat.phone.as_deref().is_some_and(is_us_phone) {
            wrong.push(chats::no_offers_to_us());
        }
    }
    let plain = template.kind == TemplateKind::Default && template.buttons.is_empty();
    if whom.chat.is_group && (!plain || row.category == "Authentication") {
        let why = "A template for a group has no buttons and is no login code.";
        wrong.push(Refusal::at("template", why).next(ANOTHER));
    }
    wrong
}

/// What it costs about: nothing after an ad, and in a group as much as for each of its people.
/// Nothing when Blank doesn't know Meta's price.
async fn cost(
    work: &Work,
    stands: &Stands,
    whom: &Whom,
    template: &Template,
) -> Result<Option<Money>, Vec<Refusal>> {
    let prices = PriceList::now(&work.shared, &work.db).await;
    let Some(prices) = prices.map_err(broke)? else {
        return Ok(None);
    };
    let who = match &whom.group {
        _ if stands.ahead(whom.chat.free_until).is_some() => Vec::new(),
        Some(group) => members(work, group.id.clone()).await?,
        None => vec![(whom.who(), 1)],
    };
    let mut cost = prices.sum(Charge::Template(template.category), &who);
    // An offer with a highest price never costs more.
    let highest = template.highest_price.as_ref();
    if let (Some(cost), Some(highest), [(who, _)]) = (&mut cost, highest, &who[..]) {
        let there = highest.in_country(country(who).unwrap_or_default());
        cost.amount = cost.amount.min(there);
    }
    Ok(cost)
}

/// Everybody in a group, each once, by their phone number or Meta's id.
async fn members(work: &Work, group: String) -> Result<Vec<(String, u64)>, Vec<Refusal>> {
    let mut find = WhatsAppFind {
        count: 200,
        ..WhatsAppFind::default()
    };
    find.find.filters.push(Filter {
        column: "state".to_string(),
        keep: vec!["in".to_string()],
        from: None,
        to: None,
    });
    let found = work.db.whatsapp_list::<WhatsAppMember>(group, find).await;
    let who = |member: WhatsAppMember| member.phone.or(member.meta_id).unwrap_or_default();
    let rows = found.map_err(broke)?.rows.into_iter();
    Ok(rows.map(|member| (who(member), 1)).collect())
}
