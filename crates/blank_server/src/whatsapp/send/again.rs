//! Sends a message that failed once more, unchanged.

use blank_db::{WhatsAppBy, WhatsAppChat, WhatsAppMessage};
use blank_whatsapp::{
    Content, Refusal, SendAgain, Sent,
    failures::NOT_DELIVERED,
    refusals::chats::{held_back, sent_already},
};
use serde_json::{Value, json};

use super::{message::no_message, people::count_people, put, stands::Stands, template, whom::Whom};
use crate::whatsapp::functions::{Answer, By, Came, Step, Work, broke, not_allowed, nothing_stops};

pub(in crate::whatsapp) async fn send_again(
    work: &Work,
    with: SendAgain,
    step: Step,
) -> Answer<SendAgain> {
    let by = WhatsAppBy::Person;
    let row = work
        .db
        .whatsapp_row::<WhatsAppMessage>(by, &[&with.message]);
    let row = row.await.map_err(broke)?.filter(|row| !row.from_customer);
    let Some(row) = row else {
        return Err(vec![no_message("message")]);
    };
    let whom = Whom::find(work, &row.chat, None).await?;
    let stands = Stands::now(work).await?;
    let mut found = stands.in_the_way(&whom);
    found.extend(not_now(&row, &stands));
    match (&row.template, &row.language) {
        (Some(name), language) => {
            let wrong = template::in_the_way(work, &stands, &whom, (name, language.as_deref()));
            found.extend(wrong.await?);
        }
        (None, _) => {
            let content: Option<Content> =
                serde_json::from_value(row.content.0.clone().into()).ok();
            let content: Vec<&Content> = content.iter().collect();
            found.extend(stands.only_a_template(&whom, &content));
        }
    }
    let warned = nothing_stops(found)?;
    if step == Step::Check {
        let would = json!({
            "to": whom.name(),
            "number": whom.number.name,
            "messages": [row.content],
        });
        return Ok((Came::Would(would), warned));
    }

    let (name, login) = (work.name().await, work.person.login().to_string());
    let (now, by_agent) = (stands.now, work.by != By::Hand);
    let goes = move |row: &mut WhatsAppMessage| {
        // Somebody else may have sent it meanwhile.
        if row.state.as_deref() == Some("failed") {
            (row.sent_by, row.login, row.by_agent) = (name, Some(login), by_agent);
            to_the_queue(row, now);
        }
    };
    let row = work.db.change_whatsapp_row(by, &[&row.id], goes).await;
    let row = row.map_err(broke)?.ok_or_else(not_allowed)?;
    if row.state.as_deref() != Some("sending") {
        return Err(vec![sent_already()]);
    }
    if row.campaign.is_none() {
        to_the_end(work, &row, now).await?;
    }
    put::hand_over(work, &whom, std::slice::from_ref(&row));
    if row.template.is_some() {
        count_people(work, &whom).await;
    }
    let (row, more) = put::stands(work, row).await?;
    let gives = Sent {
        message: row.id,
        state: row.state.unwrap_or_default(),
    };
    Ok((Came::Done(gives), warned.into_iter().chain(more).collect()))
}

/// Why it can't go again as it is. Without a number of Meta's, Meta never took it.
fn not_now(row: &WhatsAppMessage, stands: &Stands) -> Option<Refusal> {
    if row.state.as_deref() != Some("failed") {
        return Some(sent_already());
    }
    row.error?;
    let Some(at) = row.try_again_at else {
        let why = row.why.clone();
        return Some(Refusal::new(why.unwrap_or_else(|| NOT_DELIVERED.into())));
    };
    stands
        .ahead(Some(at))
        .map(|at| held_back(at, &stands.clock))
}

/// Makes a message as it was before Meta knew it. An order that could be paid for a day can be
/// paid for a whole day again.
fn to_the_queue(row: &mut WhatsAppMessage, now: i64) {
    let until = row.content.0.get("pay_before").and_then(Value::as_i64);
    if let Some(until) = until.filter(|_| row.kind == "payment") {
        let until = until + (now - row.at).max(0);
        row.content.0.insert("pay_before".into(), until.into());
    }
    row.state = Some("sending".to_string());
    row.at = now;
    (row.meta_id, row.error, row.why) = (None, None, None);
    (row.failed_at, row.try_again_at, row.handed_at) = (None, None, None);
}

/// It is the newest line of its chat now.
async fn to_the_end(work: &Work, row: &WhatsAppMessage, now: i64) -> Result<(), Vec<Refusal>> {
    let id = row.id.clone();
    let newest = move |chat: &mut WhatsAppChat| {
        if chat.last_at <= now {
            (chat.last_at, chat.last_message, chat.last_call) = (now, Some(id), None);
            (chat.waiting, chat.in_list) = (false, true);
        }
    };
    let changed = work
        .db
        .change_whatsapp_row(WhatsAppBy::Blank, &[&row.chat], newest);
    changed.await.map(drop).map_err(broke)
}
