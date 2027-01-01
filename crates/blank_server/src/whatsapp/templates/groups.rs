//! Groups of templates whose results are read together.

use blank_db::{WhatsAppBy, WhatsAppInGroup, WhatsAppTemplate, WhatsAppTemplateGroup};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    DeleteTemplateGroup, Done, Refusal, SaveTemplateGroup, TemplateGroup,
    rules::template::check_group,
};
use serde_json::json;

use super::{meta_groups, named, now::Now};
use crate::whatsapp::{
    functions::{Answer, By, Came, Step, Work, broke, nothing_stops},
    meta::{Meta, MetaError},
    news,
};

type Group = (WhatsAppTemplateGroup, Vec<WhatsAppTemplate>);

async fn groups(work: &Work) -> Result<Vec<Group>, Vec<Refusal>> {
    let groups = work.db.whatsapp_template_groups(WhatsAppBy::Person);
    groups.await.map_err(broke)
}

fn none_named(name: &str) -> Vec<Refusal> {
    let why = format!("There is no group named {name}.");
    vec![Refusal::at("name", why)]
}

pub(in crate::whatsapp) async fn save_template_group(
    work: &Work,
    with: SaveTemplateGroup,
    step: Step,
) -> Answer<SaveTemplateGroup> {
    let mut with = tidy(with);
    let groups = groups(work).await?;
    let is = |name: &str| {
        let name = name.to_lowercase();
        move |(group, _): &&Group| group.name.to_lowercase() == name
    };
    let same = groups.iter().find(is(&with.name));
    // An agent that names a group means that one. A form says which one it has open.
    let was = match (&with.was, work.by) {
        (Some(was), _) => {
            let was = groups.iter().find(|(group, _)| group.name == *was);
            Some(was.ok_or_else(|| none_named(with.was.as_deref().unwrap_or_default()))?)
        }
        (None, By::Agent { .. }) => same,
        (None, By::Hand) => None,
    };
    if let (By::Agent { .. }, Some((was, _)), true) = (work.by, was, with.note.is_empty()) {
        with.note.clone_from(&was.note);
    }
    let name = |group: &Group| group.0.name.clone();
    let mut wrong = check_group(&with, same.map(name) != was.map(name) && same.is_some());
    let mut inside = Vec::new();
    for name in &with.templates {
        match named(work, name, None).await {
            Ok(rows) => inside.extend(rows),
            Err(why) => wrong.extend(why.into_iter().map(|no| Refusal {
                at: Some("templates".to_string()),
                ..no
            })),
        }
    }
    let warned = nothing_stops(wrong)?;
    let given = TemplateGroup {
        name: with.name,
        note: with.note,
        templates: with.templates,
    };
    if step == Step::Check {
        return Ok((Came::Would(json!(given)), warned));
    }

    let now = Now::of(work).await?;
    let group = WhatsAppTemplateGroup {
        name: given.name.clone(),
        note: given.note.clone(),
        edited_at: now.at,
        meta_id: was.and_then(|(was, _)| was.meta_id.clone()),
    };
    let stays = |row: &&WhatsAppTemplate| !given.templates.contains(&row.name);
    let left: Vec<&WhatsAppTemplate> = was.iter().flat_map(|was| &was.1).filter(stays).collect();
    let into = inside.iter().map(|row| (row, Some(group.name.clone())));
    let change = Change {
        was: was.map(|(was, _)| was.clone()),
        back: placed(
            inside
                .iter()
                .chain(left.iter().copied())
                .map(|row| (row, row.group_name.clone())),
        ),
        templates: placed(into.chain(left.iter().map(|row| (*row, None)))),
        group: Some(group),
    };
    let (inside, left) = (meta_groups::ids(&inside), meta_groups::ids(left));
    change.make(work, &now, &inside, &left).await?;
    Ok((Came::Done(given), warned))
}

fn tidy(with: SaveTemplateGroup) -> SaveTemplateGroup {
    let mut templates: Vec<String> = Vec::new();
    for name in with.templates {
        let name = name.trim().to_string();
        if !name.is_empty() && !templates.contains(&name) {
            templates.push(name);
        }
    }
    SaveTemplateGroup {
        name: with.name.trim().to_string(),
        note: with.note.trim().to_string(),
        templates,
        was: with.was,
    }
}

pub(in crate::whatsapp) async fn delete_template_group(
    work: &Work,
    with: DeleteTemplateGroup,
    step: Step,
) -> Answer<DeleteTemplateGroup> {
    let name = with.name.trim();
    let groups = groups(work).await?;
    let found = groups.into_iter().find(|(group, _)| group.name == name);
    let (group, rows) = found.ok_or_else(|| none_named(name))?;
    if step == Step::Check {
        return Ok((Came::Would(json!(Done {})), Vec::new()));
    }
    let now = Now::of(work).await?;
    let change = Change {
        was: Some(group),
        group: None,
        templates: Vec::new(),
        back: placed(rows.iter().map(|row| (row, row.group_name.clone()))),
    };
    change.make(work, &now, &[], &[]).await?;
    Ok((Came::Done(Done {}), Vec::new()))
}

fn placed<'a>(
    rows: impl Iterator<Item = (&'a WhatsAppTemplate, Option<String>)>,
) -> Vec<WhatsAppInGroup> {
    rows.map(|(row, group)| ([row.name.clone(), row.language.clone()], group))
        .collect()
}

/// What becomes of a group, and where its templates were before.
struct Change {
    was: Option<WhatsAppTemplateGroup>,
    group: Option<WhatsAppTemplateGroup>,
    templates: Vec<WhatsAppInGroup>,
    back: Vec<WhatsAppInGroup>,
}

impl Change {
    /// It is written first, so that Postgres says no before Meta hears of it, and taken back
    /// when Meta doesn't do it.
    async fn make(
        self,
        work: &Work,
        now: &Now,
        inside: &[String],
        left: &[String],
    ) -> Result<(), Vec<Refusal>> {
        let _alone = work.shared.whatsapp.grouping.lock().await;
        let name =
            |group: &Option<WhatsAppTemplateGroup>| group.as_ref().map(|group| group.name.clone());
        let (was, is) = (name(&self.was), name(&self.group));
        let by = WhatsAppBy::Person;
        let group = self.group.clone();
        let begun =
            work.db
                .change_whatsapp_template_group(by, was.as_deref(), group, self.templates);
        begun.await.map_err(broke)?;
        let told = async {
            let needed =
                !inside.is_empty() || self.was.as_ref().is_some_and(|was| was.meta_id.is_some());
            let Some(account) = now.account.as_ref().filter(|_| needed) else {
                return Ok(None);
            };
            let meta = Meta::of(&work.shared, &account.id)?;
            match (
                &self.group,
                self.was.as_ref().and_then(|was| was.meta_id.as_ref()),
            ) {
                (Some(group), _) => {
                    meta_groups::tell(&meta, &account.id, group, inside, left).await
                }
                (None, Some(id)) => meta_groups::delete(&meta, id).await.map(|()| None),
                (None, None) => Ok(None),
            }
        };
        let told: Result<Option<String>, MetaError> = told.await;
        let by = WhatsAppBy::Blank;
        let kept = match (&told, is) {
            (Ok(id), Some(is)) => {
                let id = id.clone();
                let keep = move |group: &mut WhatsAppTemplateGroup| group.meta_id = id;
                work.db
                    .change_whatsapp_row(by, &[&is], keep)
                    .await
                    .map(drop)
            }
            (Ok(_), None) => Ok(()),
            (Err(_), is) => {
                work.db
                    .change_whatsapp_template_group(by, is.as_deref(), self.was, self.back)
                    .await
            }
        };
        news::changed(&work.shared, &[Part::Templates], None);
        kept.map_err(broke)?;
        told.map(drop).map_err(|no| vec![no.refusal()])
    }
}
