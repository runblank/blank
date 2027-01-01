//! What somebody filled in in a flow: it counts once for the flow, and becomes a row of the
//! list that the owner picked.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use blank_db::{
    Database, WhatsAppAnswerValue, WhatsAppAnswerValues, WhatsAppAnswering, WhatsAppBy,
    WhatsAppChat, WhatsAppFlow, WhatsAppFlowAnswer, WhatsAppMessage, WhatsAppNumber,
};
use blank_protocol::{Notice, whatsapp::Part};
use blank_whatsapp::{
    Answered, Asked, ButtonKind, Content, FlowAnswer, FlowAnswers, in_words,
    rules::address::full_phone,
};
use serde::Deserialize;
use serde_json::{Map, Value};

use super::copy;
use crate::{shared::Shared, whatsapp::news};

/// How long an answer waits for what Meta knows about its flow.
const LOOKS: Duration = Duration::from_secs(10);

/// Takes in the answers that came with a message. Meta can tell the same message twice, and
/// then nothing is counted or written again.
pub(in crate::whatsapp) async fn came(
    shared: &Arc<Shared>,
    db: &Database,
    message: &WhatsAppMessage,
) -> anyhow::Result<()> {
    let given = filled_in(&message.content.0);
    let Some(given) = given.filter(|given| given.saved_in.is_none()) else {
        return Ok(());
    };
    let mut flow = flow_of(db, message, &given).await?;
    let new = given.flow.is_empty() && !given.answers.is_empty();
    if new && !flow.as_ref().is_some_and(|flow| asks(flow, &given)) {
        // It was made at Meta since Blank looked there last.
        let looked = tokio::time::timeout(LOOKS, copy::all(shared)).await;
        if matches!(looked, Ok(Ok(()))) {
            flow = flow_of(db, message, &given).await?;
        }
    }
    let Some(flow) = flow else {
        return Ok(());
    };
    let (asked, name) = (asked(&flow), flow.name.clone());
    let mut answers = given.answers.iter();
    let list = answers.find_map(|answer| asked.get(&answer.ask)?.list.clone());
    let read = move |content: &mut Map<String, Value>| {
        let Some(given) = filled_in(content) else {
            return;
        };
        let given = Content::FlowAnswer(FlowAnswers {
            flow: name,
            answers: in_words(&asked, given.answers),
            saved_in: None,
        });
        if let Ok(Value::Object(read)) = serde_json::to_value(given) {
            *content = read;
        }
    };
    let kept = db.whatsapp_flow_answered(&message.id, &flow.name, read);
    let Some(kept) = kept.await? else {
        return Ok(());
    };
    let goes_to = match (flow.edited_here, &flow.answers_go_to) {
        // Only the message doesn't say it yet.
        _ if kept.row.is_some() => kept.list.map(|list| (Some(list), String::new())),
        // What is out still has the list it had before the change.
        (true, _) => list.map(|list| (Some(list), String::new())),
        (false, Some(called)) => Some((flow.list.clone(), called.clone())),
        (false, None) => None,
    };
    if let Some((id, called)) = goes_to {
        into_list(shared, db, message, (id.as_deref(), &called)).await?;
    }
    news::changed(shared, &[Part::Flows], None);
    Ok(())
}

/// What a message with answers holds.
fn filled_in(content: &Map<String, Value>) -> Option<FlowAnswers> {
    match Content::deserialize(Value::Object(content.clone())) {
        Ok(Content::FlowAnswer(given)) => Some(given),
        _ => None,
    }
}

/// Everything a flow asks and asked before, by the names the answers come back under.
fn asked(flow: &WhatsAppFlow) -> BTreeMap<String, Asked> {
    let asked = flow.asked.iter();
    asked
        .filter_map(|(name, asked)| Some((name.clone(), Asked::deserialize(asked).ok()?)))
        .collect()
}

/// Whether the flow knows one of the questions that were answered.
fn asks(flow: &WhatsAppFlow, given: &FlowAnswers) -> bool {
    let mut answers = given.answers.iter();
    answers.any(|answer| flow.asked.contains_key(&answer.ask))
}

/// The flow that somebody filled in: the one behind the button they answered. That one can
/// have another name by now, and then what it asked tells which it is.
async fn flow_of(
    db: &Database,
    message: &WhatsAppMessage,
    given: &FlowAnswers,
) -> anyhow::Result<Option<WhatsAppFlow>> {
    let by = WhatsAppBy::Blank;
    let behind = match &message.answers {
        _ if !given.flow.is_empty() => Some(given.flow.clone()),
        Some(id) => behind_button(db, id).await?,
        None => None,
    };
    let named = match behind {
        Some(name) => db.whatsapp_flow_named(by, &name).await?,
        None => None,
    };
    let fits = |flow| !given.flow.is_empty() || asks(flow, given);
    if named.as_ref().is_some_and(fits) {
        return Ok(named);
    }
    let names = given.answers.iter().map(|answer| answer.ask.clone());
    let asking = db.whatsapp_flow_asking(names.collect()).await?;
    Ok(asking.or(named))
}

/// The flow that a message of the business opens.
async fn behind_button(db: &Database, message: &str) -> anyhow::Result<Option<String>> {
    let message = db.whatsapp_row::<WhatsAppMessage>(WhatsAppBy::Blank, &[message]);
    let Some(message) = message.await? else {
        return Ok(None);
    };
    Ok(
        match Content::deserialize(Value::Object(message.content.0)) {
            Ok(Content::Flow { flow, .. }) => Some(flow),
            Ok(Content::Template(template)) => {
                let mut buttons = template.buttons.into_iter();
                let opens = buttons.find(|button| button.kind == ButtonKind::Flow);
                opens.map(|button| button.value)
            }
            _ => None,
        },
    )
}

/// Writes the answers into the list as a row. When the list is gone or doesn't take them, they
/// stay with the flow and in the chat.
async fn into_list(
    shared: &Arc<Shared>,
    db: &Database,
    message: &WhatsAppMessage,
    (id, called): (Option<&str>, &str),
) -> anyhow::Result<()> {
    let Some(list) = db.whatsapp_answer_list(id, called).await? else {
        return Ok(());
    };
    let Some((who, is_theirs)) = behind(db, message).await? else {
        return Ok(());
    };
    let there = db.whatsapp_answers_into_list(&message.id, &list.id, who, values, is_theirs);
    if !there.await? {
        return Ok(());
    }
    let saved = move |message: &mut WhatsAppMessage| {
        let content = &mut message.content.0;
        content.insert("saved_in".to_string(), list.name.into());
    };
    db.change_whatsapp_row(WhatsAppBy::Blank, &[&message.id], saved)
        .await?;
    // Everybody sees the new row in the list.
    shared.recheck_people().await;
    shared.tell(Notice::Changed);
    Ok(())
}

/// Who wrote a message, and what tells whether a phone number in a list is theirs. Nothing when
/// the chat is gone.
pub(in crate::whatsapp) async fn behind(
    db: &Database,
    message: &WhatsAppMessage,
) -> anyhow::Result<
    Option<(
        WhatsAppAnswering,
        impl Fn(&str) -> bool + Send + Sync + use<>,
    )>,
> {
    let by = WhatsAppBy::Blank;
    let chat = db.whatsapp_row::<WhatsAppChat>(by, &[&message.chat]);
    let Some(chat) = chat.await? else {
        return Ok(None);
    };
    let number = db.whatsapp_row::<WhatsAppNumber>(by, &[&message.number]);
    let own = number.await?.map(|number| number.phone).unwrap_or_default();
    let theirs = chat.phone.clone();
    let is_theirs = move |written: &str| theirs.is_some() && full_phone(written, &own) == theirs;
    let who = WhatsAppAnswering {
        person: chat.person,
        phone: chat.phone,
    };
    Ok(Some((who, is_theirs)))
}

/// The answers that have a column, in the shape a list takes them.
fn values(kept: &WhatsAppFlowAnswer) -> WhatsAppAnswerValues {
    let answers = kept.answers.iter();
    let answers = answers.filter_map(|answer| FlowAnswer::deserialize(answer).ok());
    let values = answers.filter_map(|answer| {
        let value = match answer.answer {
            Answered::Text(text) => WhatsAppAnswerValue::Text(text),
            Answered::Day(day) => WhatsAppAnswerValue::Day(day),
            Answered::Choices(chosen) => WhatsAppAnswerValue::Text(chosen.join(", ")),
            Answered::Yes(yes) => WhatsAppAnswerValue::Yes(yes),
            // A column holds one file. The others stand with the answers.
            Answered::Files(files) => WhatsAppAnswerValue::File(files.into_iter().next()?.path?),
        };
        Some((answer.column?, value))
    });
    values.collect()
}

/// Puts a file that was fetched into the answers it belongs to, and into the row they became.
/// Gives the chat's id, or nothing when the message was taken back meanwhile.
pub(in crate::whatsapp) async fn file_came(
    shared: &Arc<Shared>,
    db: &Database,
    place: i64,
    file: Map<String, Value>,
) -> anyhow::Result<Option<String>> {
    let path = file.get("path").and_then(Value::as_str);
    let path = path.unwrap_or_default().to_string();
    let Some(message) = db.whatsapp_answer_file_came(place, file).await? else {
        return Ok(None);
    };
    let given = filled_in(&message.content.0);
    let mut answers = given.into_iter().flat_map(|given| given.answers);
    let column = answers.find_map(|answer| match answer.answer {
        Answered::Files(files) if files.first()?.path.as_ref() == Some(&path) => answer.column,
        _ => None,
    });
    if let Some(column) = column {
        let there = db.whatsapp_answer_file_into_list(&message.id, &column, &path);
        if there.await? {
            shared.recheck_people().await;
            shared.tell(Notice::Changed);
        }
    }
    news::changed(shared, &[Part::Flows], None);
    Ok(Some(message.chat))
}
