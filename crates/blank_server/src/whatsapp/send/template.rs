//! Sends one approved template to one person or one group.

use blank_core::Filter;
use blank_db::{WhatsAppFind, WhatsAppTemplate};
use blank_whatsapp::{
    Content, Money, Refusal, SendTemplate, SentTemplateTo, Template, TemplateKind,
    refusals::{business, chats, templates},
    rules::address::is_us_phone,
};
use serde_json::{Value, json};

use super::{
    people::{count_people, too_many_people},
    put,
    stands::Stands,
    values::fill,
    whom::Whom,
};
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work, broke, nothing_stops},
    templates::file,
};

/// From October 13, 2027, Meta sends offers only for businesses that accepted its terms.
const TERMS_NEEDED_FROM: i64 = 1_823_385_600;

const ANOTHER: &str = "another active template";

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
    let cost = free(&stands, &whom, &row);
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
async fn find(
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
    let (mut wrong, clock) = (Vec::new(), &stands.clock);
    let account = stands.account.as_ref();
    match (row.state.as_str(), row.sendable_again_at) {
        ("active", _) => {}
        ("paused", Some(again)) => {
            // Once the pause is over, Meta takes it before Blank hears of that.
            let again = stands.ahead(Some(again));
            wrong.extend(again.map(|again| templates::paused(row.state_at, again, clock)));
        }
        ("disabled", _) => wrong.push(templates::disabled(row.state_at, clock)),
        (state, _) => {
            let why = format!("{} is {state}.", row.name);
            wrong.push(Refusal::at("template", why).next(ANOTHER));
        }
    }
    let stopped = account.and_then(|account| account.templates_stopped_until);
    if let Some(until) = stands.ahead(stopped) {
        wrong.push(business::templates_stopped(until, clock));
    }
    if row.category == "Marketing" {
        if whom.chat.offers_stopped_at.is_some() {
            wrong.push(chats::stopped_offers());
        }
        if whom.chat.phone.as_deref().is_some_and(is_us_phone) {
            wrong.push(chats::no_offers_to_us());
        }
        let terms = account.is_some_and(|account| account.offer_terms_at.is_some());
        if !terms && stands.now >= TERMS_NEEDED_FROM {
            wrong.push(business::offer_terms());
        }
    }
    let plain = template.kind == TemplateKind::Default && template.buttons.is_empty();
    if whom.chat.is_group && (!plain || row.category == "Authentication") {
        let why = "A template for a group has no buttons and is no login code.";
        wrong.push(Refusal::at("template", why).next(ANOTHER));
    }
    wrong
}

/// Meta charges nothing after an ad, and nothing for an update while they can be answered.
/// What it charges otherwise isn't known before.
fn free(stands: &Stands, whom: &Whom, row: &WhatsAppTemplate) -> Option<Money> {
    let after_an_ad = stands.ahead(whom.chat.free_until).is_some();
    let update = row.category == "Utility" && stands.open(&whom.chat);
    let account = stands.account.as_ref()?;
    (after_an_ad || update).then(|| {
        Some(Money {
            amount: 0,
            currency: account.currency.clone()?,
        })
    })?
}
