//! The flows, and what people filled in.

use std::collections::HashMap;

use blank_db::{Database, WhatsAppBy, WhatsAppFlow, WhatsAppFlowAnswer, WhatsAppWith};
use blank_protocol::{
    Failure,
    whatsapp::{
        FlowAnswerLine, FlowAnswersOf, FlowFound, FlowLine, FlowState, ListOf, Listed, SavedRow,
    },
};
use serde::Deserialize;

use super::{failed, find, listed, whole};
use crate::whatsapp::flows::{flow as flow_of, not_asked_for};

/// A part of the list of flows.
pub(in crate::whatsapp) async fn list(
    db: &Database,
    asked: ListOf,
) -> Result<Listed<FlowLine>, Failure> {
    let part = db.whatsapp_list::<WhatsAppFlow>((), find(asked));
    let part = part.await.map_err(failed)?;
    let lists = part.rows.iter().filter_map(|flow| flow.list.as_ref());
    let names = names(db, lists).await?;
    Ok(listed(part, |flow| FlowLine {
        questions: flow_of(&flow).questions().count() as u32,
        state: state(&flow.state),
        name: flow.name,
        text: flow.text,
        answers_go_to: flow
            .list
            .and_then(|list| names.get(&list).cloned())
            .or(flow.answers_go_to),
        sent: whole(flow.sent),
        answered: whole(flow.answered),
        edited_at: flow.edited_at,
    }))
}

fn state(state: &str) -> FlowState {
    match state {
        "published" => FlowState::Published,
        "slowed down" => FlowState::SlowedDown,
        "stopped" => FlowState::Stopped,
        "deprecated" => FlowState::Deprecated,
        _ => FlowState::Draft,
    }
}

/// What the lists with these ids are called now, as far as the person sees them.
async fn names(
    db: &Database,
    lists: impl Iterator<Item = &String>,
) -> Result<HashMap<String, String>, Failure> {
    let mut names = HashMap::new();
    for id in lists {
        if !names.contains_key(id)
            && let Some(list) = db
                .whatsapp_answer_list(Some(id), "")
                .await
                .map_err(failed)?
        {
            names.insert(id.clone(), list.name);
        }
    }
    Ok(names)
}

/// One flow by its name, when it is there.
pub(in crate::whatsapp) async fn one(
    db: &Database,
    name: String,
) -> Result<Option<FlowFound>, Failure> {
    let flow = db.whatsapp_row::<WhatsAppFlow>(WhatsAppBy::Person, &[&name]);
    let Some(mut flow) = flow.await.map_err(failed)? else {
        return Ok(None);
    };
    let (missing, not_asked_for) = missing(db, &mut flow).await?;
    Ok(Some(FlowFound {
        state: state(&flow.state),
        state_at: flow.state_at,
        why: flow.why.clone().or(missing),
        not_asked_for,
        sent: whole(flow.sent),
        answered: whole(flow.answered),
        edited_at: flow.edited_at,
        fixed: flow.fixed,
        was_out: state(flow.state_at_meta.as_ref().unwrap_or(&flow.state)) != FlowState::Draft,
        flow: flow_of(&flow),
    }))
}

/// What the owner's list doesn't have any more, so that answers can't go there, and what it
/// insists on that no question asks for. Gives the flow the name the list has now.
async fn missing(
    db: &Database,
    flow: &mut WhatsAppFlow,
) -> Result<(Option<String>, Option<String>), Failure> {
    let Some(called) = flow.answers_go_to.clone() else {
        return Ok((None, None));
    };
    let list = db.whatsapp_answer_list(flow.list.as_deref(), &called);
    let goes_out = matches!(&*flow.state, "published" | "slowed down");
    let is_used = goes_out || flow.state == "draft";
    let Some(list) = list.await.map_err(failed)? else {
        let there = match &flow.list {
            Some(id) => db.whatsapp_list_is_there(id).await.map_err(failed)?,
            None => false,
        };
        let gone = goes_out && !there;
        return Ok((gone.then(|| format!("There is no list {called}.")), None));
    };
    flow.answers_go_to = Some(list.name.clone());
    let flow = flow_of(flow);
    let mut columns = flow.questions().filter_map(|part| part.column.as_ref());
    let gone = columns.find(|column| goes_out && !list.columns.contains(column));
    let gone = gone.map(|column| format!("There is no column {column}."));
    let not_asked_for = not_asked_for(&flow, &list).filter(|_| is_used);
    Ok((gone, not_asked_for.map(|refusal| refusal.why)))
}

/// A part of what people filled in in one flow.
pub(in crate::whatsapp) async fn answers(
    db: &Database,
    asked: FlowAnswersOf,
) -> Result<Listed<FlowAnswerLine>, Failure> {
    let flow = db.whatsapp_row::<WhatsAppFlow>(WhatsAppBy::Person, &[&asked.flow]);
    let flow = flow.await.map_err(failed)?;
    let goes_to = match flow.and_then(|flow| Some((flow.answers_go_to?, flow.list))) {
        Some((called, list)) => db.whatsapp_answer_list(list.as_deref(), &called).await,
        None => Ok(None),
    };
    let goes_to = goes_to.map_err(failed)?;
    let part = db.whatsapp_list::<WhatsAppWith<WhatsAppFlowAnswer>>(asked.flow, find(asked.list));
    let part = part.await.map_err(failed)?;
    let lists = part.rows.iter().filter_map(|found| found.row.list.as_ref());
    let names = names(db, lists).await?;
    Ok(listed(part, |found| {
        let answer = found.row;
        let answers = answer.answers.iter();
        FlowAnswerLine {
            answers: answers
                .filter_map(|kept| Deserialize::deserialize(kept).ok())
                .collect(),
            saved: answer.row.and_then(|key| {
                let (name, list) = match answer.list {
                    Some(list) => (names.get(&list)?.clone(), list),
                    None => goes_to
                        .as_ref()
                        .map(|to| (to.name.clone(), to.id.clone()))?,
                };
                Some(SavedRow {
                    list,
                    name,
                    key: key.0,
                })
            }),
            chat: answer.chat,
            person: found.person,
            phone: found.phone,
            at: answer.at,
        }
    }))
}
