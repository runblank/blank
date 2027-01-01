//! One step on a template that is there: a copy of it, into the archive and out of it again, or
//! a review of the category Meta chose.

use blank_db::{WhatsAppBy, WhatsAppTemplate};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    AskPerson, Category, ChangeTemplate, PersonStep, Refusal, Stands, TemplateAction,
    TemplatePicked, TemplateState,
    refusals::templates::{MOST_AT_ONCE, in_use, too_many_at_once},
    rules::template::LONGEST_NAME,
};
use reqwest::Method;
use serde_json::json;

use super::{find, named, now::Now, picked, row, stands};
use crate::whatsapp::{
    ask_person::ask_person,
    files::wont_work,
    functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
    meta::{Meta, MetaError},
    news,
};

/// For how long Meta looks at the category again once it has changed it, in seconds.
const REVIEW_WITHIN: i64 = 60 * 24 * 60 * 60;

pub(in crate::whatsapp) async fn change_template(
    work: &Work,
    with: ChangeTemplate,
    step: Step,
) -> Answer<ChangeTemplate> {
    let row = one_of(work, &with.name, with.language.as_deref()).await?;
    let now = Now::of(work).await?;
    match with.action {
        TemplateAction::Duplicate => duplicate(work, now, &row, step).await,
        TemplateAction::Archive => {
            archive(
                work,
                &now,
                with_others(work, row, &with.others).await?,
                step,
            )
            .await
        }
        TemplateAction::Unarchive => {
            unarchive(
                work,
                &now,
                with_others(work, row, &with.others).await?,
                step,
            )
            .await
        }
        TemplateAction::AskForReview => ask_for_review(work, &now, &row, step).await,
    }
}

/// The template with this name, when it is clear which language is meant.
async fn one_of(
    work: &Work,
    name: &str,
    language: Option<&str>,
) -> Result<WhatsAppTemplate, Vec<Refusal>> {
    let mut rows = named(work, name, language).await?;
    match (rows.pop(), rows.is_empty()) {
        (Some(row), true) => Ok(row),
        (row, _) => {
            let languages = rows.iter().chain(&row).map(|row| row.language.as_str());
            let languages: Vec<&str> = languages.collect();
            let why = format!("language is one of {}.", languages.join(", "));
            Err(vec![Refusal::at("language", why)])
        }
    }
}

/// How the template will stand, or how it stands now.
fn came(stands: Stands, step: Step) -> Came<Stands> {
    match step {
        Step::Check => Came::Would(json!(stands)),
        Step::Do => Came::Done(stands),
    }
}

fn will_be(row: &WhatsAppTemplate, state: TemplateState) -> Stands {
    Stands {
        name: row.name.clone(),
        state: state.name().to_string(),
    }
}

/// Makes a draft that says the same under another name.
async fn duplicate(
    work: &Work,
    mut now: Now,
    of: &WhatsAppTemplate,
    step: Step,
) -> Answer<ChangeTemplate> {
    let mut copy = row::template(of);
    copy.name = free_name(work, &now, of).await?;
    // What is wrong with it can be put right in the draft.
    now.check(work, &copy, false, false).await?;
    let warned = nothing_stops(now.no_room().into_iter().collect())?;
    let mut draft = row::draft(&copy, now.at);
    draft.group_name.clone_from(&of.group_name);
    if step == Step::Do {
        let added = work.db.add_whatsapp_row(WhatsAppBy::Person, draft.clone());
        added.await.map_err(broke)?;
        news::changed(&work.shared, &[Part::Templates], None);
    }
    Ok((came(stands(&draft), step), warned))
}

/// The name of a copy: the first one that nobody uses and that Meta gives.
async fn free_name(work: &Work, now: &Now, of: &WhatsAppTemplate) -> Result<String, Vec<Refusal>> {
    for place in 1..=99 {
        let end = match place {
            1 => "_copy".to_string(),
            place => format!("_copy_{place}"),
        };
        let begin: String = of.name.chars().take(LONGEST_NAME - end.len()).collect();
        let name = begin + &end;
        let used = find(work, &name, &of.language).await?.is_some();
        if !used && now.name_free_at(work, &name, &of.language).await?.is_none() {
            return Ok(name);
        }
    }
    Err(vec![blank_whatsapp::refusals::name_taken("a template")])
}

/// A template with the place in the call that names it.
type Named = (String, WhatsAppTemplate);

/// The template that is named, and the others that were picked with it.
async fn with_others(
    work: &Work,
    row: WhatsAppTemplate,
    others: &[TemplatePicked],
) -> Result<Vec<Named>, Vec<Refusal>> {
    if others.len() >= MOST_AT_ONCE {
        return Err(vec![too_many_at_once()]);
    }
    let mut rows = picked(work, "others", others).await?;
    rows.retain(|(_, other)| (&other.name, &other.language) != (&row.name, &row.language));
    rows.insert(0, ("name".to_string(), row));
    Ok(rows)
}

async fn archive(work: &Work, now: &Now, rows: Vec<Named>, step: Step) -> Answer<ChangeTemplate> {
    let mut wrong = Vec::new();
    for (at, row) in &rows {
        let mut no = Vec::new();
        match row::state(row) {
            TemplateState::Active | TemplateState::Rejected => {}
            TemplateState::Archived => continue,
            TemplateState::Disabled => no.extend(now.put_away(row)),
            // Meta keeps only what it has finished with.
            TemplateState::Draft | TemplateState::InReview | TemplateState::Paused => {
                no.push(match rows.len() {
                    1 => wont_work("do", "archive"),
                    _ => wont_work(at, &row.name),
                });
            }
        }
        let campaigns = work
            .db
            .whatsapp_campaigns_to_come(&row.name, Some(&row.language));
        let campaigns = campaigns.await.map_err(broke)?;
        no.extend(campaigns.first().map(|campaign| in_use(campaign)));
        if rows.len() > 1 {
            no.iter_mut().for_each(|no| no.at = Some(at.clone()));
        }
        wrong.append(&mut no);
    }
    nothing_stops(wrong)?;
    let to = Move {
        path: "archive",
        state: TemplateState::Archived,
    };
    let goes = |row: &WhatsAppTemplate| row::state(row) != TemplateState::Archived;
    to.make(work, now, rows, goes, step).await
}

async fn unarchive(work: &Work, now: &Now, rows: Vec<Named>, step: Step) -> Answer<ChangeTemplate> {
    // Meta tells when it was something else before, such as rejected.
    let to = Move {
        path: "unarchive",
        state: TemplateState::Active,
    };
    let goes = |row: &WhatsAppTemplate| row::state(row) == TemplateState::Archived;
    to.make(work, now, rows, goes, step).await
}

/// Into the archive, or out of it.
struct Move {
    path: &'static str,
    state: TemplateState,
}

impl Move {
    /// Moves the ones that aren't there yet, and gives how the first one stands then. What Meta
    /// doesn't move stays, and so does everything when it moves none.
    async fn make(
        &self,
        work: &Work,
        now: &Now,
        mut rows: Vec<Named>,
        goes: impl Fn(&WhatsAppTemplate) -> bool,
        step: Step,
    ) -> Answer<ChangeTemplate> {
        let (first, many) = (rows[0].1.clone(), rows.len() > 1);
        rows.retain(|(_, row)| goes(row));
        let mut failed = Vec::new();
        if step == Step::Do && !rows.is_empty() {
            let (state, at) = (self.state, now.at);
            let keys = rows.iter().map(|(_, row)| key(row)).collect();
            let begin = move |row: &mut WhatsAppTemplate| row::stands(row, state, at);
            let begun = work
                .db
                .change_whatsapp_rows(WhatsAppBy::Person, keys, begin);
            if begun.await.map_err(broke)?.is_empty() {
                return Err(not_allowed());
            }
            let told = self.tell_meta(work, now, &rows).await;
            failed = match &told {
                Ok(failed) => failed.clone(),
                Err(_) => rows.iter().map(|(at, _)| (at.clone(), None)).collect(),
            };
            let stay = rows
                .iter()
                .filter(|(at, _)| failed.iter().any(|no| no.0 == *at));
            self.put_back(work, now, stay.map(|(_, row)| row.clone()).collect())
                .await?;
            news::changed(&work.shared, &[Part::Templates], None);
            told.map_err(|no| vec![no.refusal()])?;
        }
        let why = failed.iter().map(|(at, why)| Refusal {
            at: many.then(|| at.clone()),
            ..Refusal::new(why.as_deref().unwrap_or_default())
        });
        if !rows.is_empty() && failed.len() == rows.len() {
            return Err(why.collect());
        }
        let warned = why.map(Refusal::warning).collect();
        let moves = goes(&first) && !failed.iter().any(|(at, _)| at == "name");
        let stands = match moves {
            true => will_be(&first, self.state),
            false => stands(&first),
        };
        Ok((came(stands, step), warned))
    }

    /// The places of the ones that Meta didn't move, with its words for why.
    async fn tell_meta(
        &self,
        work: &Work,
        now: &Now,
        rows: &[Named],
    ) -> Result<Vec<(String, Option<String>)>, MetaError> {
        let account = now.account.as_ref().ok_or(MetaError::NoKey)?;
        let ids = rows.iter().map(|(_, row)| row.meta_id.as_deref());
        let ids: Option<Vec<&str>> = ids.collect();
        let ids = ids.ok_or(MetaError::NoAnswer)?;
        let path = format!("{}/message_templates/{}", account.id, self.path);
        let meta = Meta::of(&work.shared, &account.id)?;
        let said = meta
            .ask(Method::POST, &path, &json!({ "hsm_ids": ids }))
            .await?;
        let failed = rows.iter().zip(ids).filter_map(|((at, _), id)| {
            let why = said["failed_templates"][id].as_str()?;
            Some((at.clone(), Some(why.to_string())))
        });
        Ok(failed.collect())
    }

    /// They stand as before, unless Meta told something else meanwhile.
    async fn put_back(
        &self,
        work: &Work,
        now: &Now,
        rows: Vec<WhatsAppTemplate>,
    ) -> Result<(), Vec<Refusal>> {
        let (state, at) = (self.state, now.at);
        let keys = rows.iter().map(key).collect();
        let back = move |row: &mut WhatsAppTemplate| {
            let before = rows.iter().find(|before| key(before) == key(row));
            if let Some(before) = before
                && (row::state(row), row.state_at) == (state, at)
            {
                row.state.clone_from(&before.state);
                row.state_at = before.state_at;
                row.why.clone_from(&before.why);
            }
        };
        let back = work.db.change_whatsapp_rows(WhatsAppBy::Blank, keys, back);
        back.await.map_err(broke).map(drop)
    }
}

fn key(row: &WhatsAppTemplate) -> Vec<String> {
    vec![row.name.clone(), row.language.clone()]
}

/// Only a person can ask for it, on Meta's own site. So it waits on their Today.
async fn ask_for_review(
    work: &Work,
    now: &Now,
    row: &WhatsAppTemplate,
    step: Step,
) -> Answer<ChangeTemplate> {
    let moves = row.moves_to.as_deref().zip(row.moves_on);
    let moves = moves.filter(|(_, on)| now.at - on <= REVIEW_WITHIN);
    let Some((to, on)) = moves else {
        return Err(vec![wont_work("do", "ask Meta for a review")]);
    };
    let day = now.clock.date(on);
    let why = match on > now.at {
        true if to == Category::Marketing.name() => {
            format!("Meta will move this template to {to} on {day} because it reads like an offer.")
        }
        true => format!("Meta will move this template to {to} on {day}."),
        false => format!("Meta moved this template to {to} on {day}."),
    };
    let asked = AskPerson {
        step: PersonStep::AskForReview,
        about: Some(row.name.clone()),
        why,
    };
    let (_, warned) = ask_person(work, asked, step).await?;
    Ok((came(stands(row), step), warned))
}
