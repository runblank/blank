//! What the screens of WhatsApp show, read from its tables as the person who asks.

use blank_db::{
    Database, StoredObject, WhatsAppCall, WhatsAppCalls, WhatsAppCampaign, WhatsAppCampaigns,
    WhatsAppChat, WhatsAppChats, WhatsAppFind, WhatsAppFlow, WhatsAppLink, WhatsAppLinks,
    WhatsAppPart, WhatsAppPayment, WhatsAppProduct, WhatsAppTemplate, WhatsAppWith,
};
use blank_protocol::{
    Failure, Values, code,
    whatsapp::{ListName, ListOf, Listed, MOST_ROWS, Quality, Reason, ValuesOf, WhyNot},
};
use blank_whatsapp::{FileRef, Money};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub(super) mod calls;
pub(super) mod campaigns;
pub(super) mod chats;
pub(super) mod flows;
pub(super) mod groups;
pub(super) mod links;
pub(super) mod numbers;
pub(super) mod selling;
pub(super) mod standing;
pub(super) mod templates;

pub(super) fn failed(error: anyhow::Error) -> Failure {
    Failure::new(code::FAILED, format!("{error:#}"))
}

fn find(asked: ListOf) -> WhatsAppFind {
    let ListOf { find, from, count } = asked;
    WhatsAppFind { find, from, count }
}

/// A part of a list, each row turned into what the screen shows.
fn listed<A, B>(part: WhatsAppPart<A>, shown: impl FnMut(A) -> B) -> Listed<B> {
    Listed {
        rows: part.rows.into_iter().map(shown).collect(),
        from: part.from,
        total: part.total,
        all: part.all,
    }
}

/// A count, which is never below zero.
fn whole(count: impl Into<i64>) -> u64 {
    count.into().try_into().unwrap_or_default()
}

/// What a JSON column holds, and nothing of what can't be read.
fn filled<T: DeserializeOwned + Default>(object: &StoredObject) -> T {
    serde_json::from_value(Value::Object(object.0.clone())).unwrap_or_default()
}

/// A moment that is still to come.
pub(super) fn ahead(until: Option<i64>) -> Option<i64> {
    until.filter(|until| *until > crate::shared::unix_secs() as i64)
}

fn quality(said: &str) -> Option<Quality> {
    match said {
        "High" => Some(Quality::High),
        "Medium" => Some(Quality::Medium),
        "Low" => Some(Quality::Low),
        _ => None,
    }
}

/// A file that is known only by where it lies.
fn file_at(path: &str) -> FileRef {
    FileRef {
        path: Some(path.to_string()),
        name: path.rsplit('/').next().unwrap_or_default().to_string(),
        ..FileRef::default()
    }
}

/// A cost, which is kept in ten-thousandths of its currency, in the currency's own smallest
/// unit.
pub(super) fn cost(ten_thousandths: i64, currency: &str) -> Money {
    let smallest = smallest_unit(currency);
    Money {
        amount: (ten_thousandths + smallest / 2).div_euclid(smallest),
        currency: currency.to_string(),
    }
}

/// The same the other way round, as a table keeps it.
pub(super) fn ten_thousandths(cost: &Money) -> i64 {
    cost.amount.saturating_mul(smallest_unit(&cost.currency))
}

/// The smallest unit of a currency, in ten-thousandths of the whole one.
fn smallest_unit(currency: &str) -> i64 {
    match currency {
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX"
        | "UYI" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 10_000,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 10,
        _ => 100,
    }
}

/// The owner's list with this name or id, as its id and its name.
async fn list_called(db: &Database, called: &str) -> Result<(String, String), Failure> {
    let lists = db.lists().await.map_err(failed)?;
    let list = lists
        .into_iter()
        .find(|list| list.name == called || list.id == called);
    // A list that the person doesn't see is still named as it was written down.
    Ok(match list {
        Some(list) => (list.id, list.name),
        None => (called.to_string(), called.to_string()),
    })
}

/// Reasons added up, the most frequent first.
fn added_up(counted: impl IntoIterator<Item = (WhyNot, u64)>) -> Vec<Reason> {
    let mut reasons: Vec<Reason> = Vec::new();
    for (why, count) in counted {
        match reasons.iter_mut().find(|known| known.why == why) {
            Some(known) => known.count += count,
            None => reasons.push(Reason { why, count }),
        }
    }
    reasons.sort_by_key(|reason| std::cmp::Reverse(reason.count));
    reasons
}

/// The values one column of a list holds, each with its count.
pub(super) async fn values(db: &Database, asked: ValuesOf) -> Result<Values, Failure> {
    let ValuesOf { list, column, find } = asked;
    let values = match list {
        ListName::Chats => {
            let of = WhatsAppChats::Listed;
            db.whatsapp_values::<WhatsAppChat>(of, &column, find).await
        }
        ListName::Calls => {
            let of = WhatsAppCalls::All;
            db.whatsapp_values::<WhatsAppWith<WhatsAppCall>>(of, &column, find)
                .await
        }
        ListName::Templates => {
            db.whatsapp_values::<WhatsAppTemplate>((), &column, find)
                .await
        }
        ListName::Flows => db.whatsapp_values::<WhatsAppFlow>((), &column, find).await,
        ListName::Campaigns => {
            let of = WhatsAppCampaigns::All;
            db.whatsapp_values::<WhatsAppCampaign>(of, &column, find)
                .await
        }
        ListName::Links => {
            let of = WhatsAppLinks::Open;
            db.whatsapp_values::<WhatsAppLink>(of, &column, find).await
        }
        ListName::AdGreetings => {
            let of = WhatsAppLinks::AdGreetings;
            db.whatsapp_values::<WhatsAppLink>(of, &column, find).await
        }
        ListName::SignupLinks => {
            let of = WhatsAppLinks::SignUp;
            db.whatsapp_values::<WhatsAppLink>(of, &column, find).await
        }
        ListName::Products => {
            db.whatsapp_values::<WhatsAppProduct>((), &column, find)
                .await
        }
        ListName::Payments => {
            db.whatsapp_values::<WhatsAppWith<WhatsAppPayment>>((), &column, find)
                .await
        }
        // Meta's library isn't kept here.
        ListName::ReadyTemplates => Ok(Vec::new()),
    };
    let values = values.map_err(failed)?;
    Ok(Values {
        more: values.len() as u64 >= MOST_ROWS,
        values,
    })
}
