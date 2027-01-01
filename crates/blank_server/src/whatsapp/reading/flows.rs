//! The flows, and what people filled in.

use blank_db::{Database, WhatsAppBy, WhatsAppFlow, WhatsAppFlowAnswer, WhatsAppWith};
use blank_protocol::{
    Failure,
    whatsapp::{
        FlowAnswerLine, FlowAnswersOf, FlowFound, FlowLine, FlowState, ListOf, Listed, SavedRow,
    },
};
use blank_whatsapp::{Flow, FlowPartKind, FlowScreen};
use serde::Deserialize;

use super::{failed, find, list_called, listed, whole};

/// A part of the list of flows.
pub(in crate::whatsapp) async fn list(
    db: &Database,
    asked: ListOf,
) -> Result<Listed<FlowLine>, Failure> {
    let part = db.whatsapp_list::<WhatsAppFlow>((), find(asked));
    Ok(listed(part.await.map_err(failed)?, |flow| FlowLine {
        questions: questions(&screens(&flow)),
        state: state(&flow.state),
        name: flow.name,
        answers_go_to: flow.answers_go_to,
        sent: whole(flow.sent),
        answered: whole(flow.answered),
        edited_at: flow.edited_at,
    }))
}

fn screens(flow: &WhatsAppFlow) -> Vec<FlowScreen> {
    let screens = flow.screens.iter();
    screens
        .filter_map(|screen| FlowScreen::deserialize(screen).ok())
        .collect()
}

/// How many of the parts ask something.
fn questions(screens: &[FlowScreen]) -> u32 {
    let parts = screens.iter().flat_map(|screen| &screen.parts);
    let asks = parts.filter(|part| {
        !matches!(
            part.kind,
            FlowPartKind::LargeHeading
                | FlowPartKind::SmallHeading
                | FlowPartKind::Body
                | FlowPartKind::Caption
                | FlowPartKind::Image
        )
    });
    asks.count() as u32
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

/// One flow by its name, when it is there.
pub(in crate::whatsapp) async fn one(
    db: &Database,
    name: String,
) -> Result<Option<FlowFound>, Failure> {
    let flow = db.whatsapp_row::<WhatsAppFlow>(WhatsAppBy::Person, &[&name]);
    Ok(flow.await.map_err(failed)?.map(|flow| FlowFound {
        state: state(&flow.state),
        state_at: flow.state_at,
        why: flow.why.clone(),
        sent: whole(flow.sent),
        answered: whole(flow.answered),
        edited_at: flow.edited_at,
        flow: Flow {
            screens: screens(&flow),
            name: flow.name,
            answers_go_to: flow.answers_go_to,
            text: flow.text,
            label: flow.button,
        },
    }))
}

/// A part of what people filled in in one flow.
pub(in crate::whatsapp) async fn answers(
    db: &Database,
    asked: FlowAnswersOf,
) -> Result<Listed<FlowAnswerLine>, Failure> {
    let flow = db.whatsapp_row::<WhatsAppFlow>(WhatsAppBy::Person, &[&asked.flow]);
    let goes_to = flow
        .await
        .map_err(failed)?
        .and_then(|flow| flow.answers_go_to);
    let goes_to = match &goes_to {
        Some(called) => Some(list_called(db, called).await?),
        None => None,
    };
    let part = db.whatsapp_list::<WhatsAppWith<WhatsAppFlowAnswer>>(asked.flow, find(asked.list));
    Ok(listed(part.await.map_err(failed)?, |found| {
        let answer = found.row;
        let answers = answer.answers.iter();
        FlowAnswerLine {
            answers: answers
                .filter_map(|kept| Deserialize::deserialize(kept).ok())
                .collect(),
            saved: answer
                .row
                .zip(goes_to.clone())
                .map(|(key, (list, name))| SavedRow {
                    list,
                    name,
                    key: key.0,
                }),
            chat: answer.chat,
            person: found.person,
            phone: found.phone,
            at: answer.at,
        }
    }))
}
