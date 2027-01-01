//! Two templates against each other, with what Meta says about who blocked them.

use blank_db::WhatsAppTemplate;
use blank_whatsapp::{
    BlockedBy, COMPARED_DAYS, CompareTemplates, Compared, ComparedAtMeta, FEWEST_COMPARED, Refusal,
    TemplateFigures, refusals::templates::too_few_sent,
};
use reqwest::Method;
use serde_json::json;

use super::{named, now::Now};
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work, broke, nothing_stops},
    meta::{Meta, MetaError},
};

const DAY: i64 = 24 * 60 * 60;

pub(in crate::whatsapp) async fn compare_templates(
    work: &Work,
    with: CompareTemplates,
    step: Step,
) -> Answer<CompareTemplates> {
    let mut wrong = Vec::new();
    if !COMPARED_DAYS.contains(&with.days) {
        let days = COMPARED_DAYS.map(|days| days.to_string()).join(", ");
        wrong.push(Refusal::at("days", format!("days is one of {days}.")));
    }
    let mut rows = Vec::new();
    for (place, (at, name)) in [("first", &with.first), ("second", &with.second)]
        .into_iter()
        .enumerate()
    {
        let language = with.languages.as_ref().map(|both| both[place].as_str());
        match named(work, name, language).await {
            Ok(found) => rows.extend(found.into_iter().max_by_key(|row| row.sent)),
            Err(why) => wrong.extend(why.into_iter().map(|no| Refusal {
                at: Some(at.to_string()),
                ..no
            })),
        }
    }
    let same = matches!(&rows[..], [first, second]
        if (&first.name, &first.language) == (&second.name, &second.language));
    if same {
        wrong.push(Refusal::at(
            "second",
            "second is the same template as first.",
        ));
    }
    nothing_stops(wrong)?;
    let Ok([first, second]) = <[WhatsAppTemplate; 2]>::try_from(rows) else {
        return Err(Vec::new());
    };

    let now = Now::of(work).await?;
    let span = (now.at - i64::from(with.days) * DAY, now.at);
    let mut compared = Compared {
        first: figures(work, &now, &first, span).await?,
        second: figures(work, &now, &second, span).await?,
    };
    if step == Step::Check {
        return Ok((Came::Would(json!(compared)), Vec::new()));
    }
    // Without Meta's part there are still the numbers, and why it is missing.
    let warned = match at_meta(work, &now, &first, &second, span).await {
        Ok(Some(said)) => {
            take_over(&mut compared.first, &first, &said);
            take_over(&mut compared.second, &second, &said);
            None
        }
        Ok(None) => Some(too_few(&compared, span, &now)),
        Err(MetaError::No(_)) if fewest(&compared) < FEWEST_COMPARED => {
            Some(too_few(&compared, span, &now))
        }
        Err(no) => Some(no.refusal()),
    };
    let warned = warned.map(Refusal::warning);
    Ok((Came::Done(compared), warned.into_iter().collect()))
}

/// What is counted here for these days.
async fn figures(
    work: &Work,
    now: &Now,
    row: &WhatsAppTemplate,
    (from, to): (i64, i64),
) -> Result<TemplateFigures, Vec<Refusal>> {
    let day = |at: i64| now.clock.stamp(at).chars().take(10).collect::<String>();
    let (from, to) = (day(from), day(to));
    let days = work
        .db
        .whatsapp_template_days(&row.name, &row.language, (&from, &to));
    let mut figures = TemplateFigures {
        name: row.name.clone(),
        language: row.language.clone(),
        ..TemplateFigures::default()
    };
    for day in days.await.map_err(broke)? {
        let whole = |count: i32| u64::try_from(count).unwrap_or_default();
        figures.sent += whole(day.sent);
        figures.delivered += whole(day.delivered);
        figures.read += whole(day.read);
        figures.tapped += whole(day.tapped);
    }
    Ok(figures)
}

/// Nothing when Meta doesn't have them both.
async fn at_meta(
    work: &Work,
    now: &Now,
    first: &WhatsAppTemplate,
    second: &WhatsAppTemplate,
    (start, end): (i64, i64),
) -> Result<Option<ComparedAtMeta>, MetaError> {
    let (Some(first), Some(second)) = (&first.meta_id, &second.meta_id) else {
        return Ok(None);
    };
    let account = now.account.as_ref().ok_or(MetaError::NoKey)?;
    let meta = Meta::of(&work.shared, &account.id)?;
    let with = json!({ "template_ids": format!("[{second}]"), "start": start, "end": end });
    let said = meta
        .ask(Method::GET, &format!("{first}/compare"), &with)
        .await?;
    Ok(Some(ComparedAtMeta::read(&said)))
}

fn take_over(figures: &mut TemplateFigures, row: &WhatsAppTemplate, said: &ComparedAtMeta) {
    let Some(id) = &row.meta_id else { return };
    // Meta knows of messages that aren't counted here yet.
    if let Some(sent) = said.sent.get(id) {
        figures.sent = figures.sent.max(*sent);
    }
    let fewer = said.fewer_blocked.as_ref();
    figures.blocked_by = fewer.map(|fewer| match fewer == id {
        true => BlockedBy::Fewer,
        false => BlockedBy::More,
    });
    figures.top_reason = said.reasons.get(id).map(|why| why.to_string());
}

fn fewest(compared: &Compared) -> u64 {
    compared.first.sent.min(compared.second.sent)
}

fn too_few(compared: &Compared, (from, to): (i64, i64), now: &Now) -> Refusal {
    let few: Vec<(&str, u64)> = [&compared.first, &compared.second]
        .into_iter()
        .filter(|figures| figures.sent < FEWEST_COMPARED)
        .map(|figures| (figures.name.as_str(), figures.sent))
        .collect();
    too_few_sent(&few, from, to, &now.clock)
}
