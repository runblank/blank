//! Asks a customer whether the business may call them.

use blank_db::WhatsAppBy;
use blank_whatsapp::{
    AskToCall, CallAnswer, Content, Refusal, SendTemplate, Sent,
    refusals::chats::{SaidToCalls, asked_to_call, only_a_template},
    rules::message::check,
};
use serde_json::json;

use super::{message::IN_A_GROUP, put, stands::Stands, template::send_template, whom::Whom};
use crate::whatsapp::{
    calls,
    functions::{Answer, Came, Step, Work, broke, nothing_stops},
};

/// Asks somebody whether the business may call them: with a message of its own as long as they
/// can be written to, and with a template after that.
pub(in crate::whatsapp) async fn ask_to_call(
    work: &Work,
    with: AskToCall,
    step: Step,
) -> Answer<AskToCall> {
    let whom = Whom::find(work, &with.to, with.from.as_deref()).await?;
    let stands = Stands::now(work).await?;
    let (chat, clock) = (&whom.chat, &stands.clock);
    let mut found = stands.in_the_way(&whom);
    if chat.is_group {
        found.push(Refusal::at("to", IN_A_GROUP));
    }
    let of_number = calls::in_the_way(&whom.number, clock);
    found.extend(of_number.filter(|why| !found.contains(why)));
    let asked = chat.asked_to_call_at.zip(calls::ask_again_at(chat));
    if let Some((at, again_at)) = asked.filter(|(_, again_at)| *again_at > stands.now) {
        let said = match chat.call_answer_at.filter(|said| *said >= at) {
            None => SaidToCalls::Nothing,
            Some(said) if chat.may_call_until.is_none() => SaidToCalls::No(said),
            Some(_) => SaidToCalls::Yes,
        };
        found.push(asked_to_call(at, again_at, said, clock));
    }
    if let Some(template) = with.template {
        found.extend(wrong_template(work, &template).await?);
        nothing_stops(found)?;
        let with = SendTemplate {
            to: with.to,
            from: with.from,
            template,
            language: None,
            values: Default::default(),
        };
        let (came, warned) = send_template(work, with, step).await?;
        let came = match came {
            Came::Would(would) => Came::Would(would),
            Came::Done(sent) => Came::Done(Sent {
                message: sent.message,
                state: sent.state,
            }),
        };
        return Ok((came, warned));
    }

    let content = Content::CallPermission {
        text: with.text.trim().to_string(),
        answer: CallAnswer::Waiting,
    };
    found.extend(check(&content));
    if !stands.open(chat) {
        found.push(only_a_template().next("template, with one that carries this question"));
    }
    let warned = nothing_stops(found)?;
    if step == Step::Check {
        let would = json!({
            "to": whom.name(),
            "number": whom.number.name,
            "messages": [content],
        });
        return Ok((Came::Would(would), warned));
    }
    let rows = put::put(work, &whom, vec![content], |_| {}).await?;
    let Some(first) = rows.into_iter().next() else {
        return Err(broke(anyhow::anyhow!("a message that was added")));
    };
    let (row, more) = put::stands(work, first).await?;
    let gives = Sent {
        message: row.id,
        state: row.state.unwrap_or_default(),
    };
    Ok((Came::Done(gives), warned.into_iter().chain(more).collect()))
}

/// Only a template with the question can ask.
async fn wrong_template(work: &Work, name: &str) -> Result<Option<Refusal>, Vec<Refusal>> {
    let found = work.db.whatsapp_templates_named(WhatsAppBy::Person, name);
    let found = found.await.map_err(broke)?;
    let wrong = !found.is_empty() && !found.iter().any(calls::carries_question);
    Ok(wrong.then(|| {
        let why = "Choose a template with the button Calling permissions request.";
        Refusal::at("template", why).next("an active one with that button")
    }))
}
