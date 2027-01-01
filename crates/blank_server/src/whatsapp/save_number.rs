//! Changing a number: its name for the team, and what happens when somebody's security code
//! changes.

use blank_db::{WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{PersonStep, Refusal, SaveNumber, refusals};
use reqwest::Method;
use serde_json::json;

use super::{
    ask_person,
    functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
    meta::{Meta, MetaError},
    news,
};

pub(super) async fn save_number(work: &Work, with: SaveNumber, step: Step) -> Answer<SaveNumber> {
    let by = WhatsAppBy::Person;
    let found = work.db.whatsapp_row::<WhatsAppNumber>(by, &[&with.number]);
    let Some(number) = found.await.map_err(broke)? else {
        let why = format!("There is no number {}.", with.number);
        return Err(vec![Refusal::at("number", why)]);
    };
    let new_name = with.new_name.as_deref().map(str::trim);
    let mut wrong = Vec::new();
    if let Some(name) = new_name.filter(|name| *name != number.name) {
        let taken = work
            .db
            .whatsapp_row::<WhatsAppNumber>(WhatsAppBy::Blank, &[name]);
        if name.is_empty() {
            wrong.push(Refusal::empty("new_name", "Enter the name."));
        } else if taken.await.map_err(broke)?.is_some() {
            wrong.push(Refusal {
                at: Some("new_name".to_string()),
                ..refusals::name_taken("a number")
            });
        }
    }
    let warned = nothing_stops(wrong)?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }

    // Each part is kept as soon as Meta has it, so that Blank never says more or less than that.
    if let Some(hold) = with
        .hold_on_new_code
        .filter(|hold| *hold != number.hold_on_new_code)
    {
        let set = json!({ "user_identity_change": { "enable_identity_key_check": hold } });
        ask(work, &number, "/settings", &set).await?;
        change(work, &number.name, move |row| row.hold_on_new_code = hold).await?;
    }
    let name = new_name.unwrap_or(&number.name).to_string();
    let renamed = name.clone();
    let row = change(work, &number.name, move |row| row.name = renamed).await?;
    let mut parts = vec![Part::Standing, Part::Number];
    if name != number.name {
        // The name of its number stands on each chat, call and campaign.
        parts.extend([Part::Chats, Part::Calls, Part::Campaigns]);
        let named = [PersonStep::NameNumber];
        ask_person::done(&work.shared, &work.db, &named, &number.name).await;
    }
    news::changed(&work.shared, &parts, None);
    Ok((Came::Done(stands(&row)), warned))
}

/// Changes the number as the person, and gives how it stands then.
async fn change(
    work: &Work,
    name: &str,
    change: impl FnOnce(&mut WhatsAppNumber) + Send + 'static,
) -> Result<WhatsAppNumber, Vec<Refusal>> {
    let changed = work
        .db
        .change_whatsapp_row(WhatsAppBy::Person, &[name], change);
    changed.await.map_err(broke)?.ok_or_else(not_allowed)
}

/// Asks Meta to change something about the number.
async fn ask(
    work: &Work,
    number: &WhatsAppNumber,
    what: &str,
    with: &serde_json::Value,
) -> Result<(), Vec<Refusal>> {
    let told = async {
        let (meta, id) = at_meta(work, number)?;
        meta.ask(Method::POST, &format!("{id}{what}"), with).await
    };
    told.await.map(drop).map_err(|no| vec![no.refusal()])
}

fn at_meta<'a>(
    work: &'a Work,
    number: &'a WhatsAppNumber,
) -> Result<(Meta<'a>, &'a str), MetaError> {
    let (Some(account), Some(id)) = (&number.account_id, &number.meta_id) else {
        return Err(MetaError::NoKey);
    };
    Ok((Meta::of(&work.shared, account)?, id))
}

/// How the number stands now.
fn stands(row: &WhatsAppNumber) -> SaveNumber {
    SaveNumber {
        number: row.name.clone(),
        new_name: None,
        profile: None,
        hold_on_new_code: Some(row.hold_on_new_code),
    }
}
