//! Letting people into a group, turning them away, and taking them out.

use blank_core::Filter;
use blank_db::{
    WhatsAppBy, WhatsAppFind, WhatsAppGroup, WhatsAppGroupReport, WhatsAppGroupSaid, WhatsAppMember,
};
use blank_whatsapp::{
    ChangeMembers, MemberAction, Members, Refusal, digits,
    events::Trouble,
    refusals::groups::{full, places_left},
    rules::{self, address::is_phone, groups::MOST_PEOPLE},
};
use reqwest::Method;
use serde_json::{Value, json};

use super::{Group, refusal, told, words};
use crate::{
    shared::unix_secs,
    whatsapp::{
        functions::{Answer, By, Came, Step, Work, broke, not_allowed, nothing_stops},
        may,
        meta::MetaError,
        save_number::at_meta,
        send::{LONGEST_WAIT, LOOKS_EVERY, Stands},
    },
};

/// How somebody stands who is in a group, and who wants to be.
pub(super) const IN: &str = "in";
pub(super) const ASKED: &str = "asked to join";

/// How many people are read at once.
const AT_ONCE: u64 = 200;

/// Meta's own words for somebody who isn't there.
const NOT_IN: &str = "Participant is not a part of the group.";
const NOT_ASKED: &str = "Group join request does not exist.";

pub(in crate::whatsapp) async fn change_members(
    work: &Work,
    with: ChangeMembers,
    step: Step,
) -> Answer<ChangeMembers> {
    let group = Group::find(work, &with.group).await?;
    let stands = Stands::now(work).await?;
    let mut found = group.in_the_way(&stands);
    let (state, none) = match with.action {
        MemberAction::Remove => (IN, NOT_IN),
        MemberAction::Approve | MemberAction::Reject => (ASKED, NOT_ASKED),
    };
    let mut there = who_are(work, &group.row, &[IN, ASKED]).await?;
    there.retain(|member| member.state == state);
    let mut people: Vec<WhatsAppMember> = Vec::new();
    for (place, named) in with.people.iter().enumerate() {
        let is = there.iter().filter(|member| is_called(member, named));
        match is.collect::<Vec<_>>()[..] {
            [one] if people.iter().any(|known| known.place == one.place) => {}
            [one] => people.push(one.clone()),
            ref all => {
                let places: Vec<String> = all.iter().map(|one| one.place.to_string()).collect();
                let why = match all.is_empty() {
                    true => none.to_string(),
                    false => format!(
                        "There are several chats with {named}: {}.",
                        places.join(", ")
                    ),
                };
                found.push(Refusal::at(format!("people.{place}"), why));
            }
        }
    }
    if with.people.is_empty() {
        found.push(Refusal::empty("people", rules::EMPTY));
    }
    if with.action == MemberAction::Approve {
        let inside = usize::try_from(group.row.people).unwrap_or_default();
        match MOST_PEOPLE.saturating_sub(inside) {
            0 => found.push(full()),
            places if people.len() > places => found.push(places_left(places).warning()),
            _ => {}
        }
    }
    let warned = nothing_stops(found)?;
    if step == Step::Check {
        let names: Vec<&str> = people.iter().map(name).collect();
        let would = json!({ "group": group.row.name, "people": names, "do": with.action });
        return Ok((Came::Would(would), warned));
    }

    // It is written first, so that Postgres says no before Meta hears of it.
    let waits = match with.action {
        MemberAction::Approve => "approve",
        MemberAction::Reject => "reject",
        MemberAction::Remove => "remove",
    };
    let wait = move |row: &mut WhatsAppMember| {
        (row.waits, row.why) = (Some(waits.to_string()), None);
    };
    let keys = people.iter().map(|one| vec![one.place.to_string()]);
    let keys: Vec<Vec<String>> = keys.collect();
    may::change_all(&work.db, keys.clone(), wait).await?;
    let by = WhatsAppBy::Person;
    let written = work.db.change_whatsapp_rows(by, keys, wait).await;
    if written.map_err(broke)?.len() < people.len() {
        return Err(not_allowed());
    }
    told(&work.shared, &group.row.id);
    let said = ask(work, &group, &people, with.action).await;
    hear(work, &group.row, &people, with.action, &said).await?;
    told(&work.shared, &group.row.id);
    if let Err(no) = &said
        && *no != MetaError::NoAnswer
    {
        return Err(vec![refusal(no)]);
    }

    let now = settled(work, &group.row, &people).await?;
    let mut stay = Vec::new();
    for one in &people {
        let now = now.iter().find(|now| now.place == one.place);
        stay.extend(now.and_then(|now| now.why.clone()));
    }
    if stay.len() == people.len() {
        stay.dedup();
        return Err(stay.into_iter().map(Refusal::new).collect());
    }
    let stay = stay.into_iter().map(|why| Refusal::new(why).warning());
    let inside = now.iter().filter(|member| member.state == IN);
    let people = inside.map(|member| name(member).to_string()).collect();
    Ok((
        Came::Done(Members { people }),
        warned.into_iter().chain(stay).collect(),
    ))
}

/// What somebody in a group is called here.
fn name(member: &WhatsAppMember) -> &str {
    let phone = member.phone.as_deref().unwrap_or_default();
    match member.person.is_empty() {
        true => phone,
        false => &member.person,
    }
}

/// Whether somebody is meant: by their id in the group, by their phone number, or by name.
fn is_called(member: &WhatsAppMember, named: &str) -> bool {
    let named = named.trim();
    let phone = member.phone.as_deref().map(digits);
    member.place.to_string() == named
        || is_phone(named) && phone == Some(digits(named))
        || member.meta_id.as_deref() == Some(named)
        || member.person == named
}

/// Everybody of a group who stands like one of these, however many they are.
pub(in crate::whatsapp) async fn who_are(
    work: &Work,
    group: &WhatsAppGroup,
    states: &[&str],
) -> Result<Vec<WhatsAppMember>, Vec<Refusal>> {
    let mut find = WhatsAppFind {
        count: AT_ONCE,
        ..WhatsAppFind::default()
    };
    find.find.filters.push(Filter {
        column: "state".to_string(),
        keep: states.iter().map(|state| state.to_string()).collect(),
        from: None,
        to: None,
    });
    let mut all = Vec::new();
    loop {
        find.from = all.len() as u64;
        let part = work.db.whatsapp_list(group.id.clone(), find.clone()).await;
        let part = part.map_err(broke)?;
        let last = part.rows.is_empty();
        all.extend(part.rows);
        if last || all.len() as u64 >= part.total {
            return Ok(all);
        }
    }
}

async fn ask(
    work: &Work,
    group: &Group,
    people: &[WhatsAppMember],
    action: MemberAction,
) -> Result<Value, MetaError> {
    let (meta, _) = at_meta(work, &group.number)?;
    let id = group.row.meta_id.as_ref().ok_or(MetaError::NoKey)?;
    let mut with = json!({ "messaging_product": "whatsapp" });
    let (method, what) = match action {
        MemberAction::Approve => (Method::POST, "join_requests"),
        MemberAction::Reject => (Method::DELETE, "join_requests"),
        MemberAction::Remove => (Method::DELETE, "participants"),
    };
    let one = |member: &WhatsAppMember| match (action, &member.phone) {
        (MemberAction::Approve | MemberAction::Reject, _) => json!(member.request),
        (MemberAction::Remove, Some(phone)) => json!({ "user": phone }),
        (MemberAction::Remove, None) => json!({ "user_id": member.meta_id }),
    };
    with[what] = people.iter().map(one).collect();
    meta.ask(method, &format!("{id}/{what}"), &with).await
}

/// Keeps what Meta said at once. That somebody is in now or gone, it tells by itself a moment
/// later.
async fn hear(
    work: &Work,
    group: &WhatsAppGroup,
    people: &[WhatsAppMember],
    action: MemberAction,
    said: &Result<Value, MetaError>,
) -> Result<(), Vec<Refusal>> {
    let failed = match said {
        Ok(said) => said["failed_join_requests"].as_array(),
        // It may do it all the same.
        Err(MetaError::NoAnswer) => return Ok(()),
        Err(_) => None,
    };
    for one in people {
        let mut failed = failed.into_iter().flatten();
        let request = one.request.as_deref();
        let failed =
            failed.find(|no| request.is_some() && no["join_request_id"].as_str() == request);
        let why = match (said, failed) {
            // It didn't do anything, and whoever asked hears why.
            (Err(_), _) => None,
            (Ok(_), Some(no)) => Trouble::read(&no["errors"]).map(words),
            (Ok(_), None) => {
                if action == MemberAction::Reject {
                    turned_away(work, group, one).await?;
                }
                continue;
            }
        };
        let (by, key) = (WhatsAppBy::Blank, [&*one.place.to_string()]);
        let back = move |row: &mut WhatsAppMember| {
            if row.waits.take().is_some() {
                row.why = why;
            }
        };
        let kept = work.db.change_whatsapp_row(by, &key, back).await;
        kept.map_err(broke)?;
    }
    Ok(())
}

/// Meta says nothing more about somebody who was turned away.
async fn turned_away(
    work: &Work,
    group: &WhatsAppGroup,
    who: &WhatsAppMember,
) -> Result<(), Vec<Refusal>> {
    let report = WhatsAppGroupReport {
        number: group.number.clone(),
        meta_id: group.meta_id.clone().unwrap_or_default(),
        request: None,
        at: unix_secs() as i64,
        what: WhatsAppGroupSaid::TurnedAway(who.clone()),
    };
    let told = work.db.whatsapp_group_told(report).await;
    told.map(drop).map_err(broke)
}

/// How everybody stands: at once for somebody who sees the group, and for an agent once Meta
/// told it of each of these people.
async fn settled(
    work: &Work,
    group: &WhatsAppGroup,
    people: &[WhatsAppMember],
) -> Result<Vec<WhatsAppMember>, Vec<Refusal>> {
    let begun = tokio::time::Instant::now();
    loop {
        let now = who_are(work, group, &[IN, ASKED]).await?;
        let waits = now
            .iter()
            .any(|one| one.waits.is_some() && people.iter().any(|asked| asked.place == one.place));
        if !waits || work.by == By::Hand || begun.elapsed() >= LONGEST_WAIT {
            return Ok(now);
        }
        tokio::time::sleep(LOOKS_EVERY).await;
    }
}
