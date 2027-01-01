//! The username of a number, by which people find it without knowing the phone number.

use blank_db::{WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::{Part, Usernames};
use blank_whatsapp::{
    Clock, Refusal, SetUsername, UsernameStands, refusals::numbers as refusals,
    rules::numbers::check_username,
};
use reqwest::Method;
use serde_json::{Value, json};

use super::look::names;
use crate::{
    shared::unix_secs,
    whatsapp::{
        functions::{Answer, Came, Step, Work, broke, nothing_stops},
        links, may,
        meta::{Meta, MetaError},
        news,
        reading::ahead,
        save_number::{at_meta, change},
    },
};

/// Meta gives usernames to numbers that can write to more people a day than this.
const MORE_THAN: i32 = 250;

/// Meta takes two changes within this time.
const TWICE_IN: i64 = 14 * 24 * 60 * 60;

/// Meta's numbers for a name of another number of the business, for a number that can't have
/// one, for a name somebody else has or that it keeps for somebody, and for too many changes.
const ON_ANOTHER: i64 = 147_005;
const NOT_FOR_IT: i64 = 147_006;
const TAKEN: [i64; 2] = [147_001, 147_007];
const TOO_OFTEN: Option<i64> = Some(2_655_131);

/// What a number has, and what Meta lets it do.
pub(in crate::whatsapp) fn stands(number: &WhatsAppNumber) -> Usernames {
    Usernames {
        now: number.username.clone(),
        reserved: number.username_reserved.clone(),
        locked_until: ahead(number.username_locked_until),
        allowed: number.username.is_some()
            || number.people_a_day.is_none_or(|most| most > MORE_THAN),
    }
}

pub(in crate::whatsapp) async fn set_username(
    work: &Work,
    with: SetUsername,
    step: Step,
) -> Answer<SetUsername> {
    let number = links::number(work, &with.number).await?;
    let wanted = with.username.as_deref().unwrap_or_default().trim();
    let wanted = wanted.trim_start_matches('@').to_ascii_lowercase();
    let wanted = (!wanted.is_empty()).then_some(wanted);
    let clock = Clock::of(Some(work.db.time_zone()));
    let same = wanted == number.username;
    let seen = work.db.whatsapp_numbers(WhatsAppBy::Person).await;
    let seen = seen.map_err(broke)?;
    let hidden = hidden(work, &seen).await?;
    let other = seen.into_iter().find(|other| {
        other.name != number.name && other.username.is_some() && other.username == wanted
    });
    let mut wrong = Vec::new();
    if let Some(name) = wanted.as_deref().filter(|_| !same) {
        let now = stands(&number);
        wrong.extend(check_username(name));
        if !now.allowed {
            wrong.push(refusals::no_username_yet());
        }
        if let Some(until) = now.locked_until {
            wrong.push(refusals::username_changed_twice(until, &clock));
        }
        if let Some(other) = other.as_ref().filter(|_| !with.move_here) {
            wrong.push(refusals::username_on_number(&other.name));
        }
        // Somebody who doesn't see that number hears no more than that the name is taken.
        if hidden.iter().any(|other| has(other, name)) {
            wrong.extend(refusals::no_username(TAKEN[0], &number.name));
        }
    }
    let warned = nothing_stops(wrong)?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }
    if same {
        return Ok((Came::Done(gives(&number)), warned));
    }

    let _alone = work.shared.whatsapp.alone.lock().await;
    let new = wanted.clone();
    let keep = move |row: &mut WhatsAppNumber| {
        row.username.clone_from(&new);
        if new.is_some() {
            counts(row, unix_secs() as i64);
        }
    };
    may::change(&work.db, &[&number.name], keep).await?;
    if let Some(other) = &other {
        let keep = |row: &mut WhatsAppNumber| row.username = None;
        may::change(&work.db, &[&other.name], keep).await?;
    }
    let (meta, id) = at_meta(work, &number).map_err(|no| vec![no.refusal()])?;
    let row = match &wanted {
        Some(name) => {
            // Nobody knows whose it is at Meta when the person doesn't see every number.
            let move_here = with.move_here && (other.is_some() || hidden.is_empty());
            take(work, &meta, id, &number, name, move_here).await?
        }
        None => {
            let path = format!("{id}/username");
            let gone = meta.ask(Method::DELETE, &path, &json!({})).await;
            gone.map_err(|no| vec![no.refusal()])?;
            let free = free(&meta, id).await;
            let keep = move |row: &mut WhatsAppNumber| {
                row.username = None;
                row.username_reserved = free;
            };
            change(work, &number.name, keep).await?
        }
    };
    if let Some(other) = other {
        change(work, &other.name, |row| row.username = None).await?;
    }
    news::changed(&work.shared, &[Part::Standing, Part::Number], None);
    Ok((Came::Done(gives(&row)), warned))
}

/// The numbers of the workspace that the person doesn't see.
async fn hidden(work: &Work, seen: &[WhatsAppNumber]) -> Result<Vec<WhatsAppNumber>, Vec<Refusal>> {
    let all = work.db.whatsapp_numbers(WhatsAppBy::Blank).await;
    let mut all = all.map_err(broke)?;
    all.retain(|one| !seen.iter().any(|seen| seen.name == one.name));
    Ok(all)
}

/// Whether customers find a number by this name, or Meta keeps the name for it.
fn has(number: &WhatsAppNumber, name: &str) -> bool {
    let mut names = number.username.iter().chain(&number.username_reserved);
    names.any(|known| known == name)
}

/// Has Meta give the number this name, and keeps what it said.
async fn take(
    work: &Work,
    meta: &Meta<'_>,
    id: &str,
    number: &WhatsAppNumber,
    name: &str,
    move_here: bool,
) -> Result<WhatsAppNumber, Vec<Refusal>> {
    let action = match move_here {
        true => "force_transfer",
        false => "none",
    };
    let with = json!({ "username": name, "transfer_action": action });
    let said = meta
        .ask(Method::POST, &format!("{id}/username"), &with)
        .await;
    let now = unix_secs() as i64;
    let said = match said {
        Ok(said) => said,
        Err(MetaError::No(no)) if no.sub == TOO_OFTEN => {
            let last = number.username_changed_at.unwrap_or(now);
            let until = last.max(now - TWICE_IN) + TWICE_IN;
            let keep = move |row: &mut WhatsAppNumber| row.username_locked_until = Some(until);
            change(work, &number.name, keep).await?;
            news::changed(&work.shared, &[Part::Number], None);
            let clock = Clock::of(Some(work.db.time_zone()));
            return Err(vec![refusals::username_changed_twice(until, &clock)]);
        }
        Err(no) => return Err(vec![why_not(&no, meta, id, number).await]),
    };
    let (shown, name) = (is_shown(&said), name.to_string());
    let keep = move |row: &mut WhatsAppNumber| match shown {
        true => {
            row.username = Some(name);
            row.username_reserved.clear();
            counts(row, now);
        }
        // It is the number's, and customers see it only later.
        false => row.username_reserved = vec![name],
    };
    change(work, &number.name, keep).await
}

/// Whether customers see the name Meta has for a number. It can also only keep one for it.
pub(super) fn is_shown(said: &Value) -> bool {
    said["status"] != "reserved"
}

/// Counts a change. After the second one within 14 days the next has to wait.
fn counts(row: &mut WhatsAppNumber, now: i64) {
    let before = row.username_changed_at.filter(|at| *at > now - TWICE_IN);
    row.username_locked_until = before.map(|at| at + TWICE_IN);
    row.username_changed_at = Some(now);
}

async fn why_not(no: &MetaError, meta: &Meta<'_>, id: &str, number: &WhatsAppNumber) -> Refusal {
    let MetaError::No(said) = no else {
        return no.refusal();
    };
    // Blank looked at its own numbers, so this one isn't connected here and has no name.
    let known = match said.number {
        ON_ANOTHER => None,
        NOT_FOR_IT if number.on_phone => return refusals::on_a_phone(),
        why => refusals::no_username(why, &number.name),
    };
    let known = known.unwrap_or_else(|| Refusal::at("username", no.refusal().why));
    if !TAKEN.contains(&said.number) {
        return known;
    }
    let free = free(meta, id).await;
    match free.is_empty() {
        true => known,
        false => known.next(format!("one of: {}", free.join(", "))),
    }
}

/// The names Meta says are free for a number. None when it doesn't say.
async fn free(meta: &Meta<'_>, id: &str) -> Vec<String> {
    let path = format!("{id}/username_suggestions");
    let said = meta.ask(Method::GET, &path, &json!({})).await;
    said.map(|said| names(&said)).unwrap_or_default()
}

fn gives(row: &WhatsAppNumber) -> UsernameStands {
    let free = match row.username {
        Some(_) => Vec::new(),
        None => row.username_reserved.clone(),
    };
    UsernameStands {
        username: row.username.clone(),
        free,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_third_change_waits_for_the_first_to_be_14_days_old() {
        let day = 24 * 60 * 60;
        let mut row = WhatsAppNumber::default();
        let mut change = |on: i64| {
            counts(&mut row, on * day);
            row.username_locked_until.map(|until| until / day)
        };
        assert_eq!(change(100), None);
        assert_eq!(change(105), Some(114));
        assert_eq!(change(114), Some(119));
        assert_eq!(change(140), None);
    }
}
