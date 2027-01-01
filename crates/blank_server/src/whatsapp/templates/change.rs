//! One step on a template that is there: a copy of it, into the archive and out of it again, or
//! a review of the category Meta chose.

use blank_db::{WhatsAppBy, WhatsAppTemplate};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    AskPerson, Category, ChangeTemplate, PersonStep, Refusal, Stands, TemplateAction,
    TemplateState, refusals::templates::in_use, rules::template::LONGEST_NAME,
};
use reqwest::Method;
use serde_json::json;

use super::{find, named, now::Now, row, stands};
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
        TemplateAction::Archive => archive(work, &now, &row, step).await,
        TemplateAction::Unarchive => unarchive(work, &now, &row, step).await,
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

async fn archive(
    work: &Work,
    now: &Now,
    row: &WhatsAppTemplate,
    step: Step,
) -> Answer<ChangeTemplate> {
    let mut wrong = Vec::new();
    match row::state(row) {
        TemplateState::Active | TemplateState::Rejected => {}
        TemplateState::Archived => return Ok((came(stands(row), step), Vec::new())),
        TemplateState::Disabled => wrong.extend(now.put_away(row)),
        // Meta keeps only what it has finished with.
        TemplateState::Draft | TemplateState::InReview | TemplateState::Paused => {
            wrong.push(wont_work("do", "archive"));
        }
    }
    let campaigns = work
        .db
        .whatsapp_campaigns_to_come(&row.name, Some(&row.language));
    let campaigns = campaigns.await.map_err(broke)?;
    wrong.extend(campaigns.first().map(|campaign| in_use(campaign)));
    let warned = nothing_stops(wrong)?;
    let to = Move {
        path: "archive",
        state: TemplateState::Archived,
    };
    Ok((to.make(work, now, row, step).await?, warned))
}

async fn unarchive(
    work: &Work,
    now: &Now,
    row: &WhatsAppTemplate,
    step: Step,
) -> Answer<ChangeTemplate> {
    if row::state(row) != TemplateState::Archived {
        return Ok((came(stands(row), step), Vec::new()));
    }
    // Meta tells when it was something else before, such as rejected.
    let to = Move {
        path: "unarchive",
        state: TemplateState::Active,
    };
    Ok((to.make(work, now, row, step).await?, Vec::new()))
}

/// Into the archive, or out of it.
struct Move {
    path: &'static str,
    state: TemplateState,
}

impl Move {
    async fn make(
        &self,
        work: &Work,
        now: &Now,
        row: &WhatsAppTemplate,
        step: Step,
    ) -> Result<Came<Stands>, Vec<Refusal>> {
        if step == Step::Check {
            return Ok(Came::Would(json!(will_be(row, self.state))));
        }
        let key = [row.name.as_str(), row.language.as_str()];
        let (state, at) = (self.state, now.at);
        let begin = move |row: &mut WhatsAppTemplate| row::stands(row, state, at);
        let begun = work.db.change_whatsapp_row(WhatsAppBy::Person, &key, begin);
        let begun = begun.await.map_err(broke)?.ok_or_else(not_allowed)?;
        let told = self.tell_meta(work, now, row).await;
        if told.is_err() {
            let before = row.clone();
            let back = move |row: &mut WhatsAppTemplate| {
                if (row::state(row), row.state_at) == (state, at) {
                    row.state = before.state;
                    row.state_at = before.state_at;
                    row.why = before.why;
                }
            };
            let back = work.db.change_whatsapp_row(WhatsAppBy::Blank, &key, back);
            back.await.map_err(broke)?;
        }
        news::changed(&work.shared, &[Part::Templates], None);
        told.map_err(|why| vec![why])?;
        Ok(Came::Done(stands(&begun)))
    }

    async fn tell_meta(
        &self,
        work: &Work,
        now: &Now,
        row: &WhatsAppTemplate,
    ) -> Result<(), Refusal> {
        let asked = async {
            let account = now.account.as_ref().ok_or(MetaError::NoKey)?;
            let id = row.meta_id.as_deref().ok_or(MetaError::NoAnswer)?;
            let path = format!("{}/message_templates/{}", account.id, self.path);
            let meta = Meta::of(&work.shared, &account.id)?;
            let with = json!({ "hsm_ids": [id] });
            let said = meta.ask(Method::POST, &path, &with).await?;
            Ok(said["failed_templates"][id].as_str().map(str::to_string))
        };
        match asked.await {
            Ok(None) => Ok(()),
            Ok(Some(why)) => Err(Refusal::new(why)),
            Err::<_, MetaError>(no) => Err(no.refusal()),
        }
    }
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
