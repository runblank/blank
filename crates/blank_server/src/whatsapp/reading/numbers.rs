//! What is set for each number, and how the account at Meta stands that they share.

use blank_db::{Database, WhatsAppBy, WhatsAppChat, WhatsAppChats, WhatsAppFind, WhatsAppNumber};
use blank_protocol::{
    Failure,
    whatsapp::{
        Account, AccountNumber, BlockedOf, BlockedPerson, BlueTick, BlueTickAnswer, CallSettings,
        KeptIn, Listed, Number, NumberFound, NumberState, Offers, Paying, Profile, Usernames,
    },
};
use blank_whatsapp::Money;
use serde::de::DeserializeOwned;

use super::{failed, filled, find, listed, quality, whole};

/// One connected number as most screens show it.
pub(super) fn number(number: WhatsAppNumber) -> Number {
    Number {
        state: match number.state.as_str() {
            "disconnected" => NumberState::Disconnected,
            "stopped" => NumberState::Stopped,
            "locked" => NumberState::Locked,
            _ => NumberState::Working,
        },
        name: number.name,
        phone: number.phone,
        on_phone: number.on_phone,
        can_call: number.can_call,
        blue_tick: number.blue_tick,
        username: number.username,
        people_a_day: number.people_a_day.and_then(|most| most.try_into().ok()),
        people_left_today: number
            .people_left_today
            .and_then(|left| left.try_into().ok()),
        history_percent: number.history_percent.and_then(|part| part.try_into().ok()),
    }
}

/// One number by its name with everything that is set for it, when it is there.
pub(in crate::whatsapp) async fn one(
    db: &Database,
    name: String,
) -> Result<Option<NumberFound>, Failure> {
    let by = WhatsAppBy::Person;
    let found = db.whatsapp_row::<WhatsAppNumber>(by, &[&name]);
    let Some(found) = found.await.map_err(failed)? else {
        return Ok(None);
    };
    let account = db.whatsapp_account(by).await.map_err(failed)?;
    let blocked = WhatsAppChats::Blocked(name);
    let blocked = db.whatsapp_list::<WhatsAppChat>(blocked, WhatsAppFind::default());
    let mut profile: Profile = filled(&found.profile);
    if let Some(shown) = &found.shown_name {
        profile.name = shown.clone();
    }
    let calls = CallSettings {
        voicemail_forced_at: found.voicemail_forced_at,
        phone_system: (found.phone_system.as_ref())
            .and_then(|system| field(system, "server").zip(field(system, "port")))
            .map(|(server, port)| blank_protocol::whatsapp::PhoneSystem { server, port }),
        ..filled(&found.calls)
    };
    Ok(Some(NumberFound {
        profile,
        calls,
        new_chat: filled(&found.new_chat),
        hold_on_new_code: found.hold_on_new_code,
        blocked: blocked.await.map_err(failed)?.total,
        blue_tick: BlueTick {
            since: found.connected_at,
            verified_at: account.and_then(|account| account.verified_at),
            name_approved: found.shown_name.is_some(),
            answer: match (found.blue_tick, found.blue_tick_asked_at) {
                (true, at) => BlueTickAnswer::Yes {
                    at: at.unwrap_or(found.connected_at),
                },
                (false, Some(asked_at)) => BlueTickAnswer::Waiting { asked_at },
                (false, None) => BlueTickAnswer::NotAsked,
            },
        },
        username: Usernames {
            now: found.username.clone(),
            allowed: found.username.is_some(),
            ..Usernames::default()
        },
        pin_set_at: found.pin_set_at,
        kept_in: match found.storage.as_deref() {
            None => KeptIn::MetaDecides,
            Some("none") => KeptIn::OneHour,
            Some(country) => KeptIn::Country(country.to_string()),
        },
        number: number(found),
    }))
}

/// One field of a JSON column, when it is there and can be read.
fn field<T: DeserializeOwned>(object: &blank_db::StoredObject, name: &str) -> Option<T> {
    serde_json::from_value(object.get(name)?.clone()).ok()
}

/// A part of the people one number has blocked.
pub(in crate::whatsapp) async fn blocked(
    db: &Database,
    asked: BlockedOf,
) -> Result<Listed<BlockedPerson>, Failure> {
    let mut find = find(asked.list);
    if find.find.sort.is_none() {
        find.find.sort = Some(blank_core::SortBy {
            column: "blocked_at".to_string(),
            descending: true,
        });
    }
    let part = db.whatsapp_list::<WhatsAppChat>(WhatsAppChats::Blocked(asked.number), find);
    Ok(listed(part.await.map_err(failed)?, |chat| BlockedPerson {
        at: chat.blocked_at.unwrap_or_default(),
        chat: chat.id,
        person: chat.person,
        phone: chat.phone,
    }))
}

/// How the account at Meta stands, once a number is connected.
pub(in crate::whatsapp) async fn account(db: &Database) -> Result<Option<Account>, Failure> {
    let by = WhatsAppBy::Person;
    let Some(account) = db.whatsapp_account(by).await.map_err(failed)? else {
        return Ok(None);
    };
    let numbers = db.whatsapp_numbers(by).await.map_err(failed)?;
    // Meta counts the people of a day over all numbers, so each number says the same.
    let most = numbers.iter().find_map(|number| number.people_a_day);
    let left = numbers.iter().find_map(|number| number.people_left_today);
    let today = most.zip(left).map_or(0, |(most, left)| whole(most - left));
    let added = account.money_left.zip(account.currency);
    Ok(Some(Account {
        business: account.business,
        verified_at: account.verified_at,
        people_a_day: most.and_then(|most| most.try_into().ok()),
        people_today: today.try_into().unwrap_or(u32::MAX),
        paying: match (account.pays_by.as_deref(), added) {
            (Some("card"), _) => Paying::Card { ends_in: None },
            (Some("money added"), Some((amount, currency))) => Paying::Added {
                left: Money { amount, currency },
            },
            _ => Paying::Unknown,
        },
        numbers: numbers
            .into_iter()
            .map(|found| AccountNumber {
                quality: found.quality.as_deref().and_then(quality),
                shown_name: found.shown_name.clone(),
                number: number(found),
            })
            .collect(),
    }))
}

/// How the business stands with Meta's service for offers.
pub(in crate::whatsapp) async fn offers(db: &Database) -> Result<Offers, Failure> {
    let account = db.whatsapp_account(WhatsAppBy::Person);
    let account = account.await.map_err(failed)?.unwrap_or_default();
    let offers = &account.offers;
    Ok(Offers {
        terms_accepted_at: account.offer_terms_at,
        changes: field(offers, "changes").unwrap_or_default(),
        shares_taps: field(offers, "shares_taps").unwrap_or_default(),
        website: field(offers, "website"),
        agreement: field(offers, "agreement").unwrap_or_default(),
        meta_chooses: field(offers, "meta_chooses").unwrap_or_default(),
    })
}
