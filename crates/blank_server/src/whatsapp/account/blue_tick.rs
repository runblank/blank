//! The blue tick of a number: what Meta asks for, and what it answered.

use blank_db::{WhatsAppAccount, WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::{BlueTick, BlueTickAnswer, Part};
use blank_whatsapp::{
    AskBlueTick, Clock, Refusal, Stands, TickAtMeta, refusals::numbers as refusals,
};
use reqwest::Method;
use serde_json::json;

use crate::{
    shared::unix_secs,
    whatsapp::{
        functions::{Answer, Came, Step, Work, broke, nothing_stops},
        links, may, news, profile,
        save_number::{at_meta, change},
    },
};

/// How long after a no Meta takes another request, and how long a number has to be on its
/// platform before the first one.
const WAITS: i64 = 30 * 24 * 60 * 60;

/// How long after a request Meta may still say how the one before it stood.
const SINKS_IN: i64 = 60 * 60;

/// How a number stands with it.
pub(in crate::whatsapp) fn stands(
    number: &WhatsAppNumber,
    account: Option<&WhatsAppAccount>,
) -> BlueTick {
    BlueTick {
        since: number.connected_at,
        verified_at: account.and_then(|account| account.verified_at),
        name_approved: number.shown_name.is_some(),
        answer: answer(number),
    }
}

fn answer(number: &WhatsAppNumber) -> BlueTickAnswer {
    let asked = number.blue_tick_asked_at;
    if number.blue_tick {
        let at = number.blue_tick_at.or(asked);
        return BlueTickAnswer::Yes {
            at: at.unwrap_or(number.connected_at),
        };
    }
    match (asked, number.blue_tick_refused_at) {
        (asked, Some(at)) if asked.is_none_or(|asked| asked <= at) => BlueTickAnswer::No {
            at,
            again_at: at + WAITS,
        },
        (Some(asked_at), _) => BlueTickAnswer::Waiting { asked_at },
        (None, _) => BlueTickAnswer::NotAsked,
    }
}

/// Has Meta look whether the number gets the tick. The answer comes days later.
pub(in crate::whatsapp) async fn ask_blue_tick(
    work: &Work,
    with: AskBlueTick,
    step: Step,
) -> Answer<AskBlueTick> {
    let number = links::number(work, &with.number).await?;
    let account = work.db.whatsapp_account(WhatsAppBy::Person).await;
    let account = account.map_err(broke)?;
    let clock = Clock::of(Some(work.db.time_zone()));
    let how = stands(&number, account.as_ref());
    let warned = nothing_stops(missing(&how, &number, unix_secs() as i64, &clock))?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }
    let gives = |state: &str| Stands {
        name: number.name.clone(),
        state: state.to_string(),
    };
    if number.blue_tick {
        return Ok((Came::Done(gives("yes")), warned));
    }

    let _alone = work.shared.whatsapp.alone.lock().await;
    let now = unix_secs() as i64;
    let keep = move |row: &mut WhatsAppNumber| row.blue_tick_asked_at = Some(now);
    may::change(&work.db, &[&number.name], keep).await?;
    let (meta, id) = at_meta(work, &number).map_err(|no| vec![no.refusal()])?;
    let mut with = json!({});
    if let Some(website) = profile::known(&number).websites.first() {
        with["business_website_url"] = website.as_str().into();
    }
    if let Some(country) = account.and_then(|account| account.country) {
        with["primary_country_of_operation"] = country.into();
    }
    let path = format!("{id}/official_business_account");
    let asked = meta.ask(Method::POST, &path, &with).await;
    asked.map_err(|no| vec![no.refusal()])?;
    change(work, &number.name, keep).await?;
    news::changed(&work.shared, &[Part::Number], None);
    Ok((Came::Done(gives("asked")), warned))
}

/// Why Meta can't be asked now.
fn missing(stands: &BlueTick, number: &WhatsAppNumber, now: i64, clock: &Clock) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    match stands.answer {
        BlueTickAnswer::Yes { .. } => return wrong,
        BlueTickAnswer::Waiting { asked_at } => {
            return vec![refusals::blue_tick_asked(asked_at, clock)];
        }
        BlueTickAnswer::No { at, again_at } if again_at > now => {
            wrong.push(refusals::blue_tick_refused(at, again_at, clock));
        }
        _ => {}
    }
    if number.on_phone {
        return vec![refusals::on_a_phone()];
    }
    if stands.since + WAITS > now {
        let from = stands.since + WAITS;
        wrong.push(refusals::blue_tick_too_early(stands.since, from, clock));
    }
    if stands.verified_at.is_none() {
        wrong.push(refusals::not_verified());
    }
    if profile::known(number).websites.is_empty() {
        wrong.push(refusals::blue_tick_needs_website());
    }
    wrong
}

/// Meta told that it gave the tick or said no. That can come late and twice.
pub(in crate::whatsapp) fn decided(row: &mut WhatsAppNumber, given: bool, at: i64) {
    if given {
        row.blue_tick = true;
        row.blue_tick_at = Some(row.blue_tick_at.map_or(at, |known| known.min(at)));
    } else {
        row.blue_tick_refused_at = row.blue_tick_refused_at.max(Some(at));
    }
}

/// Takes over what Meta says when it is asked. It doesn't say since when.
pub(super) fn take_over(row: &mut WhatsAppNumber, tick: TickAtMeta, now: i64) {
    let (asked, refused) = (row.blue_tick_asked_at, row.blue_tick_refused_at);
    let waits = asked > refused;
    let just_asked = asked.is_some_and(|asked| asked > now - SINKS_IN);
    match tick {
        TickAtMeta::Given => {
            row.blue_tick = true;
            row.blue_tick_at = row.blue_tick_at.or(asked.map(|_| now));
        }
        TickAtMeta::Refused if (waits || refused.is_none()) && !just_asked => {
            row.blue_tick_refused_at = Some(now);
        }
        // Somebody asked for it at Meta.
        TickAtMeta::Waiting if !waits => row.blue_tick_asked_at = Some(now),
        TickAtMeta::NotAsked if waits && !just_asked => row.blue_tick_asked_at = None,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_no_counts_for_the_request_before_it() {
        let mut row = WhatsAppNumber {
            blue_tick_asked_at: Some(1_000),
            ..WhatsAppNumber::default()
        };
        let no = |at| BlueTickAnswer::No {
            at,
            again_at: at + WAITS,
        };
        decided(&mut row, false, 5_000);
        decided(&mut row, false, 5_000);
        assert_eq!(answer(&row), no(5_000));
        take_over(&mut row, TickAtMeta::Refused, 9_000);
        assert_eq!(answer(&row), no(5_000));
        // Asked once more, and the old no is told again.
        let asked_at = 5_000 + WAITS;
        row.blue_tick_asked_at = Some(asked_at);
        decided(&mut row, false, 5_000);
        take_over(&mut row, TickAtMeta::Refused, asked_at + 60);
        assert_eq!(answer(&row), BlueTickAnswer::Waiting { asked_at });
        let later = asked_at + 2 * SINKS_IN;
        take_over(&mut row, TickAtMeta::Refused, later);
        assert_eq!(answer(&row), no(later));
        decided(&mut row, true, later + 10);
        assert_eq!(answer(&row), BlueTickAnswer::Yes { at: later + 10 });
    }
}
