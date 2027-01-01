//! From what Meta said to what the workspace keeps of it.

use blank_db::{
    StoredObject, WhatsAppChat, WhatsAppMember, WhatsAppMessage, WhatsAppReport, WhatsAppReported,
    WhatsAppStatus,
};
use blank_whatsapp::{
    CallAnswer, Content,
    events::{Ad, Before, MessageCame, OffersSaid, Said, Status, Who},
    failures::NotDelivered,
};
use serde_json::{Map, Value};

/// Meta's number for a message that was not sent because the security code is another one.
const OTHER_CODE: i64 = 137_000;

/// How Meta's ids of calls begin.
const CALL: &str = "wacid.";

/// The chat with this person on a number, as far as Meta says.
pub(super) fn with(number: &str, who: Who) -> WhatsAppChat {
    WhatsAppChat {
        number: number.to_string(),
        phone: who.phone,
        meta_id: who.id,
        person: who.name.unwrap_or_default(),
        username: who.username,
        code: who.code,
        ..WhatsAppChat::default()
    }
}

/// The chat of a group on a number.
fn group(number: &str, meta_id: String) -> WhatsAppChat {
    WhatsAppChat {
        number: number.to_string(),
        meta_id: Some(meta_id),
        is_group: true,
        ..WhatsAppChat::default()
    }
}

fn member(who: Who) -> WhatsAppMember {
    WhatsAppMember {
        person: who.name.unwrap_or_default(),
        phone: who.phone,
        meta_id: who.id,
        ..WhatsAppMember::default()
    }
}

/// What a message from a customer, or from the phone of the business, changes here.
pub(super) fn of_message(number: &str, came: MessageCame) -> WhatsAppReport {
    message(number, came, None)
}

/// The same for a message from before the number was connected.
pub(super) fn of_old(number: &str, old: Before) -> WhatsAppReport {
    message(number, old.came, old.state)
}

fn message(number: &str, came: MessageCame, state: Option<&str>) -> WhatsAppReport {
    let (who, member) = match came.group {
        Some(id) => (group(number, id), Some(member(came.who))),
        None => (with(number, came.who), None),
    };
    let from_customer = came.from_customer;
    let what = match came.said {
        // What somebody says after the tone has the id of their call.
        Said::Message {
            file: Some(file), ..
        } if from_customer && came.id.starts_with(CALL) => WhatsAppReported::Voicemail {
            call: came.id,
            file,
        },
        Said::Message { content, file, .. } => {
            let row = WhatsAppMessage {
                from_customer,
                kind: content.kind().to_string(),
                text: content.words().to_string(),
                answers: came.answers,
                state: (!from_customer).then(|| state.unwrap_or("accepted").to_string()),
                meta_id: Some(came.id),
                on_phone: !from_customer,
                content: stored(&content),
                ..WhatsAppMessage::default()
            };
            WhatsAppReported::Message(row.into(), file)
        }
        Said::Reaction { to, emoji } => WhatsAppReported::Reaction {
            to,
            emoji,
            from_customer,
        },
        Said::Edited { message, text } => WhatsAppReported::Edited { message, text },
        Said::Deleted { message } => WhatsAppReported::Deleted { message },
        Said::MayCall { answer, by_itself } => WhatsAppReported::MayCall {
            until: match answer {
                CallAnswer::Always => Some(i64::MAX),
                CallAnswer::Until { at } => Some(at),
                CallAnswer::No | CallAnswer::Waiting => None,
            },
            by_itself,
        },
        Said::CodeChanged => WhatsAppReported::CodeChanged,
        Said::Moved { now } => WhatsAppReported::Moved {
            message: came.id,
            phone: now.phone,
            meta_id: now.id,
        },
    };
    let mut report = WhatsAppReport {
        who,
        member,
        ad_picture: None,
        at: came.at,
        what,
    };
    if let Some(ad) = came.ad {
        from_ad(&mut report, ad);
    }
    report
}

/// Notes the ad that brought somebody here.
fn from_ad(report: &mut WhatsAppReport, ad: Ad) {
    let mut shown = Map::new();
    shown.insert("title".to_string(), ad.title.clone().into());
    shown.insert("text".to_string(), ad.text.into());
    if let Some(address) = ad.address {
        shown.insert("address".to_string(), address.into());
    }
    report.who.from_ad = Some(ad.title);
    report.who.from_ad_at = Some(report.at);
    report.who.ad = Some(blank_db::Stored(shown));
    report.ad_picture = ad.picture;
}

/// What the workspace keeps of a content.
fn stored(content: &Content) -> StoredObject {
    let written = match serde_json::to_value(content) {
        Ok(Value::Object(written)) => written,
        _ => Map::new(),
    };
    blank_db::Stored(written)
}

/// What a status changes here. Some of Meta's reasons also say something about the customer.
pub(super) fn of_status(number: &str, status: Status) -> Vec<WhatsAppReport> {
    let (who, member) = match status.group {
        Some(id) => (group(number, id), status.who.clone().map(member)),
        None => (with(number, status.who.clone().unwrap_or_default()), None),
    };
    let report = |who: WhatsAppChat, what| WhatsAppReport {
        who,
        member: None,
        ad_picture: None,
        at: status.at,
        what,
    };
    let trouble = status.trouble.filter(|_| status.state == "failed");
    let reason = trouble.as_ref().map(|trouble| trouble.number);
    let not_delivered = reason.map(NotDelivered::of);
    let price = status.price;
    let kept = WhatsAppStatus {
        meta_id: status.message,
        id: status.ours,
        state: status.state.to_string(),
        cost: price.as_ref().filter(|price| !price.costs).map(|_| 0),
        counted_as: price.map(|price| price.category),
        made_template: status.made_template,
        error: reason.and_then(|number| i32::try_from(number).ok()),
        why: trouble.map(|trouble| {
            let words = not_delivered.and_then(NotDelivered::words);
            words.map_or(trouble.words, str::to_string)
        }),
        try_again_at: not_delivered
            .and_then(NotDelivered::again_after)
            .map(|seconds| status.at + seconds),
        free_until: status.free_until,
    };
    let mut all = vec![WhatsAppReport {
        member,
        ..report(who.clone(), WhatsAppReported::Status(kept.into()))
    }];
    if !who.is_group && status.who.is_some() {
        all.extend(match reason {
            Some(OTHER_CODE) => Some(report(who, WhatsAppReported::CodeChanged)),
            _ if not_delivered == Some(NotDelivered::OffersStopped) => {
                Some(report(who, WhatsAppReported::Offers { stopped: true }))
            }
            _ => None,
        });
    }
    all
}

/// What somebody said about offers in WhatsApp itself.
pub(super) fn of_offers(number: &str, said: OffersSaid) -> WhatsAppReport {
    WhatsAppReport {
        who: with(number, said.who),
        member: None,
        ad_picture: None,
        at: said.at,
        what: WhatsAppReported::Offers {
            stopped: said.stopped,
        },
    }
}
