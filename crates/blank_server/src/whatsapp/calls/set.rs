//! Setting how a number takes calls.

use blank_db::{WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    Clock, Refusal, SetCalls,
    refusals::{business, chats},
    rules::numbers::check_calls,
};
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{
    at_meta::{HOURS_AT_META, for_meta, read_week},
    merge::merged,
    moment,
    settings::{TRUSTED_FROM, as_given, known, put},
};
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work, broke, nothing_stops},
    links, news,
    save_number::{at_meta, change},
};

pub(in crate::whatsapp) async fn set_calls(
    work: &Work,
    with: SetCalls,
    step: Step,
) -> Answer<SetCalls> {
    let _alone = work.shared.whatsapp.calls.setting.lock().await;
    let number = links::number(work, &with.number).await?;
    let clock = Clock::of(Some(work.db.time_zone()));
    usable(&number, &clock)?;
    let before = known(&number, &clock, moment());
    let mut wrong = Vec::new();
    let few = number.people_a_day.filter(|most| *most < TRUSTED_FROM);
    if let (Some(true), false, Some(most)) = (with.on, before.on, few) {
        wrong.push(chats::no_calls_yet(most.try_into().unwrap_or_default()));
    }
    let after = merged(work, &before, &with, &clock, &mut wrong);
    wrong.extend(check_calls(&as_given(&number.name, &after)));
    let warned = nothing_stops(wrong)?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }

    let zone = work.db.time_zone();
    let told = for_meta(&after, &clock, zone);
    // A number that Meta wasn't asked about yet may have anything set there.
    let had = match number.calls.is_empty() {
        true => Map::new(),
        false => for_meta(&before, &clock, zone),
    };
    let chosen = with.voicemail.is_some();
    let new = after.clone();
    let hours = read_week(&told["call_hours"]);
    let keep = move |row: &mut WhatsAppNumber| {
        put(row, &new);
        row.calls.insert(HOURS_AT_META.to_string(), json!(hours));
        // Somebody has decided about the voicemail since.
        row.voicemail_forced_at = row.voicemail_forced_at.filter(|_| !chosen);
    };
    let row = change(work, &number.name, keep).await?;
    let mut changes = told;
    changes.retain(|name, value| had.get(name) != Some(value));
    if let Err(no) = tell(work, &number, changes).await {
        back(work, number).await?;
        return Err(no);
    }
    news::changed(&work.shared, &[Part::Standing, Part::Number], None);
    Ok((Came::Done(as_given(&row.name, &after)), warned))
}

/// Calls can only be set for a number that is used only in Blank, and that Meta still knows.
fn usable(number: &WhatsAppNumber, clock: &Clock) -> Result<(), Vec<Refusal>> {
    if number.on_phone {
        let why = chats::calls_on_the_phone();
        return Err(vec![why.next("nothing in Blank: it is set on the phone")]);
    }
    if number.state == "disconnected" {
        let why = business::disconnected(&number.name, number.state_at, clock);
        return Err(vec![why]);
    }
    Ok(())
}

/// Gives Meta what is new.
async fn tell(
    work: &Work,
    number: &WhatsAppNumber,
    changes: Map<String, Value>,
) -> Result<(), Vec<Refusal>> {
    if changes.is_empty() {
        return Ok(());
    }
    let told = async {
        let (meta, id) = at_meta(work, number)?;
        let with = json!({ "calling": changes });
        meta.ask(Method::POST, &format!("{id}/settings"), &with)
            .await
    };
    told.await.map(drop).map_err(|no| vec![no.refusal()])
}

/// Puts back what a number kept about its calls before Meta said no.
async fn back(work: &Work, before: WhatsAppNumber) -> Result<(), Vec<Refusal>> {
    let name = before.name.clone();
    let back =
        work.db
            .change_whatsapp_row::<WhatsAppNumber>(WhatsAppBy::Blank, &[&name], move |row| {
                row.calls = before.calls;
                row.phone_system = before.phone_system;
                row.can_call = before.can_call;
                row.voicemail_forced_at = before.voicemail_forced_at;
            });
    back.await.map(drop).map_err(broke)
}
