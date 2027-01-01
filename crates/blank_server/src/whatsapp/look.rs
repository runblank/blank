//! How an account and its numbers stand at Meta. Blank keeps it, and looks again when Meta
//! tells that something changed, because then it is right however late the news came.

use std::sync::Arc;

use blank_db::{Database, WhatsAppAccount, WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{AccountAtMeta, NumberAtMeta, PeopleADay};
use reqwest::Method;
use serde_json::json;

use super::{
    meta::{Meta, MetaError, MetaNo},
    news,
};
use crate::shared::{Shared, unix_secs};

/// The most numbers that are read at once.
const MOST_NUMBERS: u32 = 100;

/// The most parts of the list of numbers that are read.
const MOST_PARTS: usize = 20;

/// Asks Meta to describe the account.
pub(super) async fn account(meta: &Meta<'_>, account: &str) -> Result<AccountAtMeta, MetaError> {
    let with = json!({ "fields": AccountAtMeta::FIELDS });
    let said = meta.ask(Method::GET, account, &with).await?;
    AccountAtMeta::read(&said).ok_or(MetaError::NoAnswer)
}

/// Asks Meta for the numbers of the account.
pub(super) async fn numbers(
    meta: &Meta<'_>,
    account: &str,
) -> Result<Vec<NumberAtMeta>, MetaError> {
    let path = format!("{account}/phone_numbers");
    let mut with = json!({
        "fields": NumberAtMeta::FIELDS,
        "sort": "last_onboarded_time.desc",
        "limit": MOST_NUMBERS,
    });
    let mut numbers = Vec::new();
    for _ in 0..MOST_PARTS {
        let said = meta.ask(Method::GET, &path, &with).await?;
        let part = said["data"].as_array().ok_or(MetaError::NoAnswer)?;
        numbers.extend(part.iter().filter_map(NumberAtMeta::read));
        if said["paging"]["next"].is_null() {
            break;
        }
        with["after"] = said["paging"]["cursors"]["after"].clone();
    }
    Ok(numbers)
}

/// Asks Meta for one number, or gives nothing when the key no longer reaches it.
pub(super) async fn number(meta: &Meta<'_>, id: &str) -> Result<Option<NumberAtMeta>, MetaError> {
    let with = json!({ "fields": NumberAtMeta::FIELDS });
    let said = reached(meta.ask(Method::GET, id, &with).await)?;
    Ok(said.as_ref().and_then(NumberAtMeta::read))
}

/// Gives nothing when Meta says that the key no longer reaches what was asked about.
pub(super) fn reached<T>(asked: Result<T, MetaError>) -> Result<Option<T>, MetaError> {
    match asked {
        Ok(said) => Ok(Some(said)),
        Err(MetaError::No(no)) if out_of_reach(&no) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether Meta says that the key is no longer good for this, and not only that something
/// went wrong for now.
fn out_of_reach(no: &MetaNo) -> bool {
    match no.number {
        10 | 190 | 200..=299 => true,
        100 => no.sub == Some(33),
        _ => false,
    }
}

/// Takes over what Meta says about a number, and leaves what it doesn't say.
pub(super) fn fill(row: &mut WhatsAppNumber, at_meta: &NumberAtMeta) {
    row.meta_id = Some(at_meta.id.clone());
    row.phone = at_meta.phone.clone();
    row.on_phone = at_meta.on_phone;
    row.blue_tick = at_meta.blue_tick;
    row.fast = at_meta.fast;
    if !at_meta.name.is_empty() {
        row.shown_name = Some(at_meta.name.clone());
    }
    match &at_meta.name_in_review {
        Some(name) => row
            .profile
            .insert("name_in_review".to_string(), name.as_str().into()),
        None => row.profile.remove("name_in_review"),
    };
    if let Some(quality) = at_meta.quality {
        row.quality = Some(quality.name().to_string());
    }
    match at_meta.people_a_day {
        Some(PeopleADay::Most(most)) => row.people_a_day = i32::try_from(most).ok(),
        Some(PeopleADay::NoLimit) => row.people_a_day = None,
        None => {}
    }
}

/// Keeps the account as Meta describes it.
pub(super) async fn keep_account(db: &Database, at_meta: &AccountAtMeta) -> anyhow::Result<()> {
    let found = at_meta.clone();
    let now = unix_secs() as i64;
    let take_over = move |row: &mut WhatsAppAccount| {
        row.business_id = found.business_id.or(row.business_id.take());
        row.business = found.business;
        row.currency = found.currency.or(row.currency.take());
        row.country = found.country.or(row.country.take());
        row.problem = found.problem;
        row.verified_at = found.verified.then(|| row.verified_at.unwrap_or(now));
        row.offer_terms_at = match found.offer_terms {
            true => row.offer_terms_at.or(Some(now)),
            false => None,
        };
    };
    let by = WhatsAppBy::Blank;
    let changed = db.change_whatsapp_row::<WhatsAppAccount>(by, &[&at_meta.id], take_over.clone());
    if changed.await?.is_none() {
        let mut row = WhatsAppAccount {
            id: at_meta.id.clone(),
            ..WhatsAppAccount::default()
        };
        take_over(&mut row);
        db.add_whatsapp_row(by, row).await?;
    }
    Ok(())
}

/// No old chats come from the phone of the number with this id at Meta. The team may have
/// given it another name meanwhile.
pub(super) async fn no_old_chats(shared: &Arc<Shared>, id: &str) -> anyhow::Result<()> {
    let Some(db) = shared.database() else {
        return Ok(());
    };
    let by = WhatsAppBy::Blank;
    for number in db.whatsapp_numbers(by).await? {
        if number.meta_id.as_deref() == Some(id) {
            let changed = db.change_whatsapp_row::<WhatsAppNumber>(by, &[&number.name], |row| {
                row.history_percent = None;
            });
            changed.await?;
            news::changed(shared, &[Part::Standing], None);
        }
    }
    Ok(())
}
