//! Making a group, and changing its name, its photo and what it is for.

use std::{path::Path, sync::Arc};

use blank_core::file_field::path_in;
use blank_db::{Database, WHATSAPP_ASKED, WhatsAppBy, WhatsAppGroup, WhatsAppNumber};
use blank_whatsapp::{
    FileRef, Joining, Refusal, SaveGroup, SavedGroup,
    refusals::groups::number_has_none,
    rules::{
        files::Attached,
        groups::{check_group, wrong_photo},
    },
};
use reqwest::Method;
use serde_json::{Value, json};

use super::{Group, answered, can_have, of_number, refusal, told, went};
use crate::{
    shared::Shared,
    whatsapp::{
        files::{self, Found, Goes, wont_work},
        functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
        links,
        meta::{Meta, MetaError},
        photo,
        save_number::at_meta,
        send::{Stands, which_number},
    },
};

pub(in crate::whatsapp) async fn save_group(
    work: &Work,
    with: SaveGroup,
    step: Step,
) -> Answer<SaveGroup> {
    let stands = Stands::now(work).await?;
    let mut wrong = check_group(&with);
    let before = match &with.group {
        Some(group) => Some(Group::find(work, group).await?),
        None => None,
    };
    let number = match &before {
        Some(group) => {
            wrong.extend(group.in_the_way(&stands));
            wrong.extend(fixed(&with, &group.row));
            None
        }
        None => match a_number(work, with.number.as_deref()).await {
            Ok(number) => {
                wrong.extend(of_number(&number, &stands));
                wrong.extend((!can_have(&number)).then(number_has_none));
                Some(number)
            }
            Err(why) => {
                wrong.extend(why);
                None
            }
        },
    };
    let known = before.as_ref().and_then(|group| group.row.photo.as_deref());
    let photo = with.photo.as_deref().filter(|path| Some(*path) != known);
    let photo = match photo {
        Some(path) => match a_photo(work, path).await {
            Ok(photo) => Some(photo),
            Err(why) => {
                wrong.push(why);
                None
            }
        },
        None => None,
    };
    let warned = nothing_stops(wrong)?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }

    let photo = match photo {
        Some(photo) => Some(keep(work, photo).await?),
        None => None,
    };
    let (group, more) = match (before, number) {
        (Some(before), _) => change(work, before, &with, photo).await?,
        (None, Some(number)) => (make(work, &number, &with, photo).await?, None),
        (None, None) => return Err(vec![number_has_none()]),
    };
    let warned = warned.into_iter().chain(more).collect();
    Ok((Came::Done(SavedGroup { group }), warned))
}

/// The number a new group is on. It only has to be named when several can have groups.
async fn a_number(work: &Work, named: Option<&str>) -> Result<WhatsAppNumber, Vec<Refusal>> {
    if let Some(named) = named {
        return links::number(work, named).await;
    }
    let numbers = work.db.whatsapp_numbers(WhatsAppBy::Person).await;
    let mut numbers = numbers.map_err(broke)?;
    numbers.retain(|number| can_have(number) && number.state != "disconnected");
    if numbers.len() > 1 {
        let which = which_number(&numbers);
        return Err(vec![Refusal {
            at: Some("number".to_string()),
            why: which.why.replacen("from", "number", 1),
            ..which
        }]);
    }
    numbers.pop().ok_or_else(|| vec![number_has_none()])
}

/// What is the same for as long as there is the group.
fn fixed(with: &SaveGroup, row: &WhatsAppGroup) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    if let Some(number) = with.number.as_ref().filter(|number| **number != row.number) {
        wrong.push(wont_work("number", number));
    }
    if let Some(joining) = with.joining
        && (joining == Joining::Approved) != row.approves
    {
        let joining = json!(joining);
        wrong.push(wont_work("joining", joining.as_str().unwrap_or_default()));
    }
    wrong
}

/// A photo that somebody chose, once nothing is wrong with it.
async fn a_photo(work: &Work, path: &str) -> Result<Found, Refusal> {
    let missing = || Refusal::at("photo", format!("There is no file {path}."));
    let file = FileRef {
        path: Some(path.to_string()),
        ..FileRef::default()
    };
    let mut found = files::given(work, &file).await.ok_or_else(missing)?;
    let at = found.at.clone();
    let small = found.file.size <= files::MOST_READ;
    // Its size is looked up apart, because that takes a while.
    let read = tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(at).ok().filter(|_| small)?;
        photo::fit(bytes)
    });
    let read = read.await.ok().flatten();
    if let Some(read) = &read {
        (found.file.width, found.file.height) = (Some(read.width), Some(read.height));
    }
    match wrong_photo(&found.file) {
        Some(why) => Err(why),
        None if read.is_none_or(|read| read.mime != "image/jpeg") => {
            Err(wont_work("photo", &found.file.name))
        }
        None => Ok(found),
    }
}

/// Puts a photo with the files of WhatsApp, and gives where it lies there.
async fn keep(work: &Work, photo: Found) -> Result<String, Vec<Refusal>> {
    let name = photo.file.name.clone();
    let folder = work.shared.folder().unwrap_or(Path::new(""));
    let kept = files::keep(folder, photo, Goes::As(Attached::Photo)).await;
    let path = kept.map_err(broke)?.and_then(|kept| kept.file.path);
    path.ok_or_else(|| vec![wont_work("photo", &name)])
}

/// Makes a group and gives its id, before Meta tells that it is there. Its photo goes to Meta
/// after that.
async fn make(
    work: &Work,
    number: &WhatsAppNumber,
    with: &SaveGroup,
    photo: Option<String>,
) -> Result<String, Vec<Refusal>> {
    let approves = with.joining == Some(Joining::Approved);
    let row = WhatsAppGroup {
        name: with.name.trim().to_string(),
        about: with.about.as_deref().unwrap_or_default().trim().to_string(),
        number: number.name.clone(),
        state: "making".to_string(),
        approves,
        request: Some(WHATSAPP_ASKED.to_string()),
        new_photo: photo,
        ..WhatsAppGroup::default()
    };
    // It is written first, so that Postgres says no before Meta hears of it.
    let row = work.db.add_whatsapp_row(WhatsAppBy::Person, row).await;
    let row = row.map_err(broke)?;
    told(&work.shared, &row.id);
    let mut asks = json!({
        "messaging_product": "whatsapp",
        "subject": row.name,
        "join_approval_mode": if approves { "approval_required" } else { "auto_approve" },
    });
    if !row.about.is_empty() {
        asks["description"] = row.about.clone().into();
    }
    let said = async {
        let (meta, id) = at_meta(work, number)?;
        meta.ask(Method::POST, &format!("{id}/groups"), &asks).await
    };
    let said = said.await;
    let none = |row: &mut WhatsAppGroup| row.state = "failed".to_string();
    let kept = answered(&work.db, &row.id, &said, none);
    kept.await.map_err(broke)?;
    if let Err(no) = &said
        && *no != MetaError::NoAnswer
    {
        // There never was one, and whoever wanted it hears why.
        let (by, key) = (WhatsAppBy::Blank, [row.id.as_str()]);
        let gone = work.db.remove_whatsapp_row::<WhatsAppGroup>(by, &key);
        gone.await.map_err(broke)?;
        told(&work.shared, &row.id);
        return Err(vec![refusal(no)]);
    }
    Ok(row.id)
}

/// Changes what is different. Gives the group's id, and why Meta didn't do a part of it.
async fn change(
    work: &Work,
    mut group: Group,
    with: &SaveGroup,
    photo: Option<String>,
) -> Result<(String, Option<Refusal>), Vec<Refusal>> {
    let id = group.row.id.clone();
    let about = with.about.as_deref().map(str::trim);
    let meta_id = group.made(work).await?;
    let name = Some(with.name.trim()).filter(|name| *name != group.row.name);
    let about = about.filter(|about| *about != group.row.about);
    if name.is_none() && about.is_none() && photo.is_none() {
        return Ok((id, None));
    }
    let new_photo = photo.clone();
    let waits = move |row: &mut WhatsAppGroup| {
        row.request = Some(WHATSAPP_ASKED.to_string());
        row.new_photo = new_photo.or(row.new_photo.take());
        row.why = None;
    };
    let (by, key) = (WhatsAppBy::Person, [id.as_str()]);
    let row = work.db.change_whatsapp_row(by, &key, waits).await;
    row.map_err(broke)?.ok_or_else(not_allowed)?;
    told(&work.shared, &id);
    let said = async {
        let (meta, _) = at_meta(work, &group.number)?;
        ask(&work.shared, &meta, &meta_id, (name, about), photo).await
    };
    let said = said.await;
    let none = |row: &mut WhatsAppGroup| row.new_photo = None;
    answered(&work.db, &id, &said, none).await.map_err(broke)?;
    told(&work.shared, &id);
    if let Err(no) = &said
        && *no != MetaError::NoAnswer
    {
        return Err(vec![refusal(no)]);
    }
    // What was wrong with an earlier change is over.
    let before = WhatsAppGroup {
        why: None,
        ..group.row
    };
    let row = went(work, before.clone()).await?;
    let why = row.why.clone().filter(|_| row.request.is_none());
    let same = (&row.name, &row.about, &row.photo) == (&before.name, &before.about, &before.photo);
    match why.map(Refusal::new) {
        Some(why) if same => Err(vec![why]),
        why => Ok((id, why.map(Refusal::warning))),
    }
}

/// Asks Meta for another name, another photo, or other words about what a group is for.
async fn ask(
    shared: &Shared,
    meta: &Meta<'_>,
    group: &str,
    words: (Option<&str>, Option<&str>),
    photo: Option<String>,
) -> Result<Value, MetaError> {
    let photo = match photo {
        Some(path) => {
            let at = shared.folder().and_then(|folder| path_in(folder, &path));
            let read = tokio::fs::read(at.ok_or(MetaError::NotReached)?).await;
            Some(read.map_err(|_| MetaError::NotReached)?)
        }
        None => None,
    };
    meta.change_group(group, words, photo).await
}

/// Hands Meta the photo of a group that it has just made.
pub(super) async fn hand_over_photo(
    shared: &Arc<Shared>,
    db: &Database,
    group: &WhatsAppGroup,
) -> anyhow::Result<()> {
    let (by, id) = (WhatsAppBy::Blank, group.id.clone());
    let photo = group.new_photo.clone();
    let waits = move |row: &mut WhatsAppGroup| {
        (row.request, row.new_photo) = (Some(WHATSAPP_ASKED.to_string()), photo);
    };
    db.change_whatsapp_row(by, &[&id], waits).await?;
    let number = db.whatsapp_row::<WhatsAppNumber>(by, &[&group.number]);
    let account = number.await?.and_then(|number| number.account_id);
    let said = async {
        let meta = Meta::of(shared, &account.ok_or(MetaError::NoKey)?)?;
        let (Some(meta_id), photo) = (&group.meta_id, group.new_photo.clone()) else {
            return Err(MetaError::NoKey);
        };
        ask(shared, &meta, meta_id, (None, None), photo).await
    };
    let said = said.await;
    let why = said.as_ref().err().map(|no| refusal(no).why);
    let none = |row: &mut WhatsAppGroup| (row.new_photo, row.why) = (None, why);
    answered(db, &id, &said, none).await?;
    told(shared, &id);
    Ok(())
}
