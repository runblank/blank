//! Making a group, and changing its name and what it is for.

use blank_db::{WHATSAPP_ASKED, WhatsAppBy, WhatsAppGroup, WhatsAppNumber};
use blank_whatsapp::{
    Joining, Refusal, SaveGroup, SavedGroup, refusals::groups::number_has_none,
    rules::groups::check_group,
};
use reqwest::Method;
use serde_json::json;

use super::{Group, answered, can_have, of_number, refusal, told, went};
use crate::whatsapp::{
    files::wont_work,
    functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
    links,
    meta::MetaError,
    save_number::at_meta,
    send::{Stands, which_number},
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
    let warned = nothing_stops(wrong)?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }

    let (group, more) = match (before, number) {
        (Some(before), _) => change(work, before, &with).await?,
        (None, Some(number)) => (make(work, &number, &with).await?, None),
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

/// Makes a group and gives its id, before Meta tells that it is there.
async fn make(
    work: &Work,
    number: &WhatsAppNumber,
    with: &SaveGroup,
) -> Result<String, Vec<Refusal>> {
    let approves = with.joining == Some(Joining::Approved);
    let row = WhatsAppGroup {
        name: with.name.trim().to_string(),
        about: with.about.as_deref().unwrap_or_default().trim().to_string(),
        number: number.name.clone(),
        state: "making".to_string(),
        approves,
        request: Some(WHATSAPP_ASKED.to_string()),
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
) -> Result<(String, Option<Refusal>), Vec<Refusal>> {
    let id = group.row.id.clone();
    let about = with.about.as_deref().map(str::trim);
    let meta_id = group.made(work).await?;
    let name = Some(with.name.trim()).filter(|name| *name != group.row.name);
    let about = about.filter(|about| *about != group.row.about);
    if name.is_none() && about.is_none() {
        return Ok((id, None));
    }
    let waits = |row: &mut WhatsAppGroup| {
        row.request = Some(WHATSAPP_ASKED.to_string());
        row.why = None;
    };
    let (by, key) = (WhatsAppBy::Person, [id.as_str()]);
    let row = work.db.change_whatsapp_row(by, &key, waits).await;
    row.map_err(broke)?.ok_or_else(not_allowed)?;
    told(&work.shared, &id);
    let said = async {
        let (meta, _) = at_meta(work, &group.number)?;
        meta.change_group(&meta_id, name, about).await
    };
    let said = said.await;
    answered(&work.db, &id, &said, |_| {})
        .await
        .map_err(broke)?;
    told(&work.shared, &id);
    if let Err(no) = &said
        && *no != MetaError::NoAnswer
    {
        return Err(vec![refusal(no)]);
    }
    let before = group.row;
    let row = went(work, before.clone()).await?;
    let why = row.why.clone().filter(|_| row.request.is_none());
    let same = (&row.name, &row.about) == (&before.name, &before.about);
    match why.map(Refusal::new) {
        Some(why) if same => Err(vec![why]),
        why => Ok((id, why.map(Refusal::warning))),
    }
}
