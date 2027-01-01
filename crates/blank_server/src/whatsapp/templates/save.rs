//! Saving a template: a draft, or beside a template that Meta has already what replaces it
//! once that is submitted.

use blank_db::{WhatsAppBy, WhatsAppTemplate};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{Refusal, SaveTemplate, SavedTemplate, Template, TemplateState};
use serde_json::json;

use super::{
    find,
    now::Now,
    row,
    written::{Written, goes, workspace},
};
use crate::whatsapp::{
    files::{self, wont_work},
    functions::{Answer, By, Came, Step, Work, broke, not_allowed},
    news,
};

pub(in crate::whatsapp) async fn save_template(
    work: &Work,
    with: SaveTemplate,
    step: Step,
) -> Answer<SaveTemplate> {
    let was = with.was.clone();
    let by_form = with.form.is_some();
    let mut made = Written::read(work, with).await;
    let (name, language) = (made.template.name.clone(), made.template.language.clone());
    let named = find(work, &name, &language).await?;
    let (before, taken) = match was {
        Some((old, spoken)) if (&old, &spoken) != (&name, &language) => {
            (find(work, &old, &spoken).await?, named.is_some())
        }
        Some(_) => (named, false),
        // An agent that names a template means the one that is there.
        None if !by_form => (named, false),
        None => (None, named.is_some()),
    };

    let mut now = Now::of(work).await?;
    let at_meta = before.as_ref().filter(|row| !is_draft(row));
    let found = now.check(work, &made.template, taken, at_meta.is_some());
    let mut wrong = found.await?;
    wrong.splice(0..0, made.wrong);
    let (warned, mut mistakes): (Vec<_>, Vec<_>) = wrong.into_iter().partition(|no| no.warns);
    if !by_form {
        mistakes.iter_mut().for_each(as_given);
    }
    let mut stops = match &before {
        Some(row) => not_here(&now, row, &made.template),
        None => now.no_room().into_iter().collect(),
    };
    // Without a name and a language there is nothing it could be found by.
    let nameless = |no: &Refusal| matches!(no.at.as_deref(), Some("name" | "language"));
    if !stops.is_empty() || mistakes.iter().any(nameless) {
        stops.extend(mistakes);
        return Err(stops);
    }
    if step == Step::Check {
        let draft = made.template;
        return Ok((
            Came::Would(json!(SavedTemplate { draft, mistakes })),
            warned,
        ));
    }

    let bad_file = |no: &Refusal| no.at.as_deref().is_some_and(|at| at.contains("header"));
    if let Some(found) = made.file.take().filter(|_| !mistakes.iter().any(bad_file)) {
        let (workspace, goes) = (workspace(work), goes(&made.template.header));
        let kept = files::keep(&workspace, found, goes).await;
        match (kept.map_err(broke)?, made.template.header.file_mut()) {
            (Some(kept), Some(file)) => *file = kept.file,
            (_, file) => {
                let name = file.map(|file| file.name.clone()).unwrap_or_default();
                mistakes.push(wont_work("header.file", &name));
            }
        }
    } else if let (By::Agent { .. }, Some(file)) = (work.by, made.template.header.file_mut()) {
        // It isn't with the workspace's files, and where an agent found it is nobody's business.
        file.path = None;
    }
    put(work, before, &made.template, now.at).await?;
    news::changed(&work.shared, &[Part::Templates], None);
    let draft = made.template;
    Ok((Came::Done(SavedTemplate { draft, mistakes }), warned))
}

fn is_draft(row: &WhatsAppTemplate) -> bool {
    row::state(row) == TemplateState::Draft
}

/// Why this can't be saved over the template that is there. One that Meta has keeps its name,
/// and once it was approved its category too.
fn not_here(now: &Now, row: &WhatsAppTemplate, template: &Template) -> Vec<Refusal> {
    if is_draft(row) {
        return Vec::new();
    }
    let mut wrong: Vec<Refusal> = now.not_editable(row).into_iter().collect();
    if row.name != template.name {
        wrong.push(wont_work("name", &template.name));
    }
    if row.language != template.language {
        wrong.push(wont_work("language", &template.language));
    }
    let category = template.category.name();
    if row.category != category && row::state(row) != TemplateState::Rejected {
        wrong.push(wont_work("category", category));
    }
    wrong
}

/// Writes it down as the person.
async fn put(
    work: &Work,
    before: Option<WhatsAppTemplate>,
    template: &Template,
    now: i64,
) -> Result<(), Vec<Refusal>> {
    let (by, template) = (WhatsAppBy::Person, template.clone());
    let Some(before) = before else {
        let mut row = WhatsAppTemplate {
            name: template.name.clone(),
            language: template.language.clone(),
            state: TemplateState::Draft.name().to_string(),
            state_at: now,
            edited_at: now,
            ..WhatsAppTemplate::default()
        };
        row::write(&mut row, &template);
        return work
            .db
            .add_whatsapp_row(by, row)
            .await
            .map(drop)
            .map_err(broke);
    };
    let key = [before.name.as_str(), before.language.as_str()];
    let changed = work
        .db
        .change_whatsapp_row::<WhatsAppTemplate>(by, &key, move |row| {
            if is_draft(row) {
                row.name.clone_from(&template.name);
                row.language.clone_from(&template.language);
                row.edited_at = now;
                row::write(row, &template);
            } else {
                let edited = template != row::template(row);
                row.edit = edited.then(|| row::object(&template));
            }
        });
    changed.await.map_err(broke)?.ok_or_else(not_allowed)?;
    Ok(())
}

/// Names the place of a mistake as an agent writes it.
fn as_given(wrong: &mut Refusal) {
    let Some(at) = wrong.at.take() else { return };
    let (first, rest) = at.split_once('.').unwrap_or((&at, ""));
    let sample_of_button = rest.strip_suffix(".sample").filter(|_| first == "buttons");
    wrong.at = Some(match (first, sample_of_button) {
        (_, Some(place)) => format!("samples.button.{place}"),
        ("body", _) => "text".to_string(),
        ("header", _) => "parts.header".to_string(),
        ("header_samples", _) => format!("samples.header.{rest}"),
        ("footer" | "buttons", _) => format!("parts.{at}"),
        ("kind" | "code", _) => format!("special.{rest}"),
        _ => at,
    });
}
