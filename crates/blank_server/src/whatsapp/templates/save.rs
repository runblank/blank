//! Saving a template: a draft, or beside a template that Meta has already what replaces it
//! once that is submitted.

use std::collections::HashMap;

use blank_db::{WhatsAppBy, WhatsAppTemplate};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{Refusal, SampleFile, SaveTemplate, SavedTemplate, Template, TemplateState};
use serde_json::json;

use super::{
    find,
    given::as_given,
    now::Now,
    row,
    written::{Written, workspace},
};
use crate::whatsapp::{
    files::{self, Goes, wont_work},
    functions::{Answer, Came, Step, Work, broke, not_allowed},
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
    let bad_fields: Vec<String> = mistakes.iter().filter_map(|no| no.at.clone()).collect();
    if !by_form {
        mistakes.iter_mut().for_each(as_given);
    }
    let mut stops = match &before {
        Some(row) => not_here(&now, row, &made.template),
        None => now.no_room().into_iter().collect(),
    };
    // Without a name and a language there is nothing it could be found by, and without what it
    // is made from it would be another template.
    let hopeless = |no: &Refusal| {
        let at = no.at.as_deref();
        matches!(at, Some("name" | "language" | "special" | "ready_template"))
    };
    if !stops.is_empty() || mistakes.iter().any(hopeless) {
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

    let (workspace, mut kept) = (workspace(work), HashMap::new());
    for SampleFile { at, goes, file } in made.files {
        if bad_fields.contains(&at) {
            continue;
        }
        let name = file.file.name.clone();
        let file = files::keep(&workspace, file, Goes::As(goes)).await;
        match file.map_err(broke)? {
            Some(file) => drop(kept.insert(at, file.file)),
            None => {
                let mut wrong = wont_work(&at, &name);
                if !by_form {
                    as_given(&mut wrong);
                }
                mistakes.push(wrong);
            }
        }
    }
    for SampleFile { at, file, .. } in made.template.files_mut() {
        match kept.remove(&at) {
            Some(kept) => *file = kept,
            // It doesn't lie with the files of WhatsApp.
            None if !by_form => file.path = None,
            None => {}
        }
    }
    // The drafts of campaigns that use it follow its new name.
    let renamed = before
        .as_ref()
        .is_some_and(|row| (&row.name, &row.language) != (&name, &language));
    put(work, before, &made.template, now.at).await?;
    let follow: &[Part] = if renamed { &[Part::Campaigns] } else { &[] };
    news::changed(&work.shared, &[&[Part::Templates], follow].concat(), None);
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
        let row = row::draft(&template, now);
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
