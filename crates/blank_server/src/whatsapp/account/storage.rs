//! Where Meta keeps the messages of a number: where it likes, in one country, or nowhere for
//! longer than an hour. It can only be changed while the number isn't registered, so Blank
//! takes the number out at Meta for that and registers it again at once.

use std::{sync::Arc, time::Duration};

use blank_db::WhatsAppNumber;
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    Clock, Refusal, SetStorage, country_code, country_name, refusals::numbers::on_a_phone,
};
use reqwest::Method;
use serde_json::{Value, json};

use super::{disconnected, look::look};
use crate::{
    shared::Shared,
    whatsapp::{
        functions::{Answer, Came, Step, Work, broke, nothing_stops},
        links,
        meta::{Meta, MetaError},
        news,
        save_number::change,
        set_up::register,
    },
};

/// What the table says when Meta keeps nothing for longer than an hour.
const NOWHERE: &str = "none";

/// The names of the two choices that are no country.
const META_DECIDES: &str = "Where Meta decides";
const ONE_HOUR: &str = "Delete after 1 hour";

/// The countries Meta offers, and the name it gives the one that stands for more.
const COUNTRIES: [&str; 14] = [
    "AU", "BH", "BR", "CA", "DE", "ID", "JP", "IN", "SG", "ZA", "KR", "CH", "AE", "GB",
];
const FOR_THE_EU: (&str, &str) = ("DE", "Germany (EU)");

/// How long a number waits until Meta is asked to register it once more, when Meta wasn't
/// reached.
const TRIES_AFTER: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(10),
    Duration::from_secs(30),
];

/// Reads how it is set at Meta, as the table has it.
pub(super) fn read(said: &Value) -> Option<String> {
    match said["status"].as_str()? {
        "IN_COUNTRY_STORAGE_ENABLED" => {
            let country = said["data_localization_region"].as_str()?;
            Some(country_code(country).unwrap_or(country).to_string())
        }
        "NO_STORAGE_ENABLED" => Some(NOWHERE.to_string()),
        _ => None,
    }
}

/// The name of a place, as people choose it.
fn name(place: Option<&str>) -> &str {
    match place {
        None => META_DECIDES,
        Some(NOWHERE) => ONE_HOUR,
        Some(code) if code == FOR_THE_EU.0 => FOR_THE_EU.1,
        Some(code) => country_name(code).unwrap_or(code),
    }
}

/// The place somebody named, as the table has it.
fn place(named: &str) -> Option<Option<&'static str>> {
    let named = named.trim();
    let all = [None, Some(NOWHERE)].into_iter().chain(COUNTRIES.map(Some));
    let mut all = all.map(|place| (place, name(place)));
    let by_name = all.find(|(_, name)| name.eq_ignore_ascii_case(named));
    by_name.map(|(place, _)| place).or_else(|| {
        let code = country_code(named)?;
        COUNTRIES.contains(&code).then_some(Some(code))
    })
}

pub(in crate::whatsapp) async fn set_storage(
    work: &Work,
    with: SetStorage,
    step: Step,
) -> Answer<SetStorage> {
    let number = links::number(work, &with.number).await?;
    let clock = Clock::of(Some(work.db.time_zone()));
    let place = place(&with.keep_in);
    let mut wrong = Vec::new();
    match number.on_phone {
        true => wrong.push(on_a_phone()),
        false => wrong.extend(disconnected(&number, &clock)),
    }
    if place.is_none() {
        let countries = COUNTRIES.map(|code| name(Some(code)));
        let names = [&[META_DECIDES, ONE_HOUR][..], &countries].concat();
        let why = format!("keep_in is one of {}.", names.join(", "));
        wrong.push(Refusal::at("keep_in", why));
    }
    let warned = nothing_stops(wrong)?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }
    let place = place.flatten().map(str::to_string);
    let gives = |row: &WhatsAppNumber| SetStorage {
        number: row.name.clone(),
        keep_in: name(row.storage.as_deref()).to_string(),
    };
    if place == number.storage {
        return Ok((Came::Done(gives(&number)), warned));
    }

    // Once the number is out it has to come back, also when nobody waits for that any more.
    let moved = tokio::spawn(moved(work.shared.clone(), number.clone(), place.clone()));
    let moved = moved.await.map_err(|error| broke(error.into()))?;
    if let Err(no) = moved {
        // Part of it may be set.
        look(&work.shared, &number).await;
        return Err(vec![no.refusal()]);
    }
    let row = change(work, &number.name, move |row| row.storage = place).await?;
    news::changed(&work.shared, &[Part::Number], None);
    Ok((Came::Done(gives(&row)), warned))
}

/// Takes the number out at Meta, sets the place, and registers it again.
async fn moved(
    shared: Arc<Shared>,
    number: WhatsAppNumber,
    place: Option<String>,
) -> Result<(), MetaError> {
    let (Some(account), Some(id)) = (&number.account_id, &number.meta_id) else {
        return Err(MetaError::NoKey);
    };
    let _alone = shared.whatsapp.alone.lock().await;
    let folder = shared.folder().ok_or(MetaError::NoKey)?;
    let meta = Meta::of(&shared, account)?;
    let path = format!("{id}/deregister");
    let out = meta.ask(Method::POST, &path, &json!({})).await;
    let mut set = out.map(drop);
    if set.is_ok() {
        for status in steps(number.storage.as_deref(), place.as_deref()) {
            let with = json!({ "storage_configuration": status });
            let path = format!("{id}/settings");
            set = meta.ask(Method::POST, &path, &with).await.map(drop);
            if set.is_err() {
                break;
            }
        }
    } else if matches!(set, Err(MetaError::No(_) | MetaError::NotReached)) {
        return set;
    }
    for wait in TRIES_AFTER {
        match register(folder, &meta, account, id).await {
            Err(MetaError::NotReached | MetaError::NoAnswer) => tokio::time::sleep(wait).await,
            Ok(()) => return set,
            Err(no) => return Err(no),
        }
    }
    Err(MetaError::NotReached)
}

/// What is set at Meta one after the other, to get from one place to another.
fn steps(from: Option<&str>, to: Option<&str>) -> Vec<Value> {
    let over = from.map(|from| match from {
        NOWHERE => json!({ "status": "NO_STORAGE_DISABLED" }),
        _ => json!({ "status": "IN_COUNTRY_STORAGE_DISABLED" }),
    });
    let new = to.map(|to| match to {
        NOWHERE => json!({ "status": "NO_STORAGE_ENABLED", "retention_minutes": 60 }),
        country => json!({
            "status": "IN_COUNTRY_STORAGE_ENABLED",
            "data_localization_region": country,
        }),
    });
    over.into_iter().chain(new).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_found_by_the_name_people_choose() {
        assert_eq!(place(META_DECIDES), Some(None));
        assert_eq!(place("delete after 1 hour"), Some(Some(NOWHERE)));
        assert_eq!(place("Germany (EU)"), Some(Some("DE")));
        assert_eq!(place("Germany"), Some(Some("DE")));
        assert_eq!(place("India"), Some(Some("IN")));
        assert_eq!(place("France"), None);
        assert!(COUNTRIES.iter().all(|code| name(Some(code)) != *code));
    }
}
