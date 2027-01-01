//! The PIN of a number, which Meta wants whenever the number is registered. Only a person
//! changes it, and it is never in the database.

use blank_db::WhatsAppNumber;
use blank_protocol::whatsapp::{NewPin, Part};
use blank_whatsapp::{
    PersonStep, Refusal, refusals::numbers::on_a_phone, rules::numbers::wrong_pin,
};
use reqwest::Method;
use serde_json::json;

use crate::{
    shared::unix_secs,
    whatsapp::{
        ask_person,
        functions::{Work, broke, not_allowed},
        key, links, news,
        save_number::{at_meta, change},
    },
};

/// How long it is.
const PIN_DIGITS: usize = 6;

/// Changes it at Meta, and keeps it for when the number is registered again. Gives since when
/// it stands.
pub(in crate::whatsapp) async fn change_pin(
    work: &Work,
    asked: NewPin,
) -> Result<i64, Vec<Refusal>> {
    let may = work.db.whatsapp_allows("whatsapp.numbers", "UPDATE").await;
    if !may.map_err(broke)? {
        return Err(not_allowed());
    }
    let number = links::number(work, &asked.number).await?;
    if number.on_phone {
        return Err(vec![on_a_phone()]);
    }
    let pin = asked.pin;
    let other_length = (pin.len() != PIN_DIGITS).then_some("The PIN has 6 digits.");
    if let Some(why) = wrong_pin(&pin, &pin).or(other_length) {
        return Err(vec![Refusal::at("pin", why)]);
    }

    let _alone = work.shared.whatsapp.alone.lock().await;
    let told = async {
        let (meta, id) = at_meta(work, &number)?;
        meta.ask(Method::POST, id, &json!({ "pin": pin })).await
    };
    told.await.map_err(|no| vec![no.refusal()])?;
    let now = unix_secs() as i64;
    let keep = move |row: &mut WhatsAppNumber| row.pin_set_at = Some(now);
    change(work, &number.name, keep).await?;
    let kept = match (work.shared.folder(), &number.account_id, &number.meta_id) {
        (Some(folder), Some(account), Some(id)) => key::change(folder, account, |key| {
            key.pins.insert(id.clone(), pin);
        })
        .is_ok(),
        _ => false,
    };
    if !kept {
        // Blank sets a new one when it has to register the number.
        tracing::warn!("the new PIN of a WhatsApp number could not be kept");
    }
    let done = [PersonStep::ChangePin];
    ask_person::done(&work.shared, &work.db, &done, &number.name).await;
    news::changed(&work.shared, &[Part::Number], None);
    Ok(now)
}
