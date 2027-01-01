//! What a change makes of the settings for calls.

use blank_protocol::whatsapp::{ButtonFor, CallSettings, SpecialDay};
use blank_whatsapp::{Clock, Refusal, SetCalls, Weekday, country_code};

use super::moment;
use crate::whatsapp::functions::{By, Work};

/// The settings as they will be. What is missing in the change stays as it is.
pub(super) fn merged(
    work: &Work,
    known: &CallSettings,
    with: &SetCalls,
    clock: &Clock,
    wrong: &mut Vec<Refusal>,
) -> CallSettings {
    let mut now = known.clone();
    now.on = with.on.unwrap_or(known.on);
    now.offer_call_back = with.offer_call_back.unwrap_or(known.offer_call_back);
    if let Some(hours) = &with.hours {
        // A day that isn't named stays as it is, and is closed when there were no hours yet.
        let week = known.hours.clone().unwrap_or_default();
        let days = Weekday::ALL.into_iter().enumerate();
        let days = days.map(|(place, day)| hours.get(&day).or(week.get(place)).cloned());
        let days = days.map(Option::unwrap_or_default).collect();
        now.hours = (!hours.is_empty()).then_some(days);
    }
    if let Some(days) = &with.special_days {
        if with.only_these_days {
            now.special_days.clear();
        }
        let today = clock.day(moment());
        for (place, special) in days.iter().enumerate() {
            let at = format!("special_days.{place}.day");
            let day = clock.read(&special.day).map(|at| clock.day(at));
            let Some(day) = day.filter(|day| *day == special.day.trim()) else {
                let why = format!("There is no day {}.", special.day);
                wrong.push(Refusal::at(at, why).next("a day like 2027-01-14"));
                continue;
            };
            if day < today {
                // In a form it can have become yesterday meanwhile.
                if work.by != By::Hand {
                    wrong.push(Refusal::at(at, "Choose a time in the future."));
                }
                continue;
            }
            now.special_days.retain(|other| other.day != day);
            let hours = special.hours.clone();
            now.special_days.push(SpecialDay { day, hours });
        }
        now.special_days.sort_by(|a, b| a.day.cmp(&b.day));
    }
    if let Some(who) = &with.button_for {
        match button_for(who) {
            Ok(who) => now.button_for = who,
            Err(why) => wrong.push(why),
        }
    }
    now
}

fn button_for(who: &str) -> Result<ButtonFor, Refusal> {
    Ok(match who.trim().to_lowercase().as_str() {
        "everyone" => ButtonFor::Everyone,
        "nobody" => ButtonFor::Nobody,
        _ => {
            let code = |named: &str| {
                let why = format!("There is no country {}.", named.trim());
                let why = Refusal::at("button_for", why);
                let code = country_code(named).map(str::to_string);
                code.ok_or_else(|| why.next("everyone, nobody, or countries by name"))
            };
            let named = who.split(',').filter(|named| !named.trim().is_empty());
            let mut codes = named.map(code).collect::<Result<Vec<_>, _>>()?;
            codes.sort();
            codes.dedup();
            match codes.is_empty() {
                true => ButtonFor::Nobody,
                false => ButtonFor::Countries(codes),
            }
        }
    })
}
