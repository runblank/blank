//! Flows, the forms that open inside WhatsApp: making them, publishing them, and what comes
//! of the answers.

use blank_db::{WhatsAppAnswerList, WhatsAppBy, WhatsAppFlow};
use blank_whatsapp::{Flow, FlowScreen, Refusal, refusals::none_named};
use serde::Deserialize;

use super::{
    files::wont_work,
    functions::{Work, broke},
};
use crate::shared::unix_secs;

pub(super) mod answers;
pub(super) mod copy;
mod pictures;
pub(super) mod publish;
pub(super) mod remove;
pub(super) mod save;

/// A flow as the form holds it.
pub(super) fn flow(row: &WhatsAppFlow) -> Flow {
    Flow {
        name: row.name.clone(),
        answers_go_to: row.answers_go_to.clone(),
        text: row.text.clone(),
        label: row.button.clone(),
        screens: screens(row),
    }
}

/// The screens of a flow, and none that can't be read.
pub(super) fn screens(row: &WhatsAppFlow) -> Vec<FlowScreen> {
    let screens = row.screens.iter();
    screens
        .filter_map(|screen| FlowScreen::deserialize(screen).ok())
        .collect()
}

/// The list the answers go to, as the person who asks sees it, or why they can't go there.
/// Nothing when they only stay in the chat.
async fn list(
    work: &Work,
    flow: &Flow,
    id: Option<&str>,
) -> Result<Option<Result<WhatsAppAnswerList, Refusal>>, Vec<Refusal>> {
    let Some(called) = &flow.answers_go_to else {
        return Ok(None);
    };
    let list = work.db.whatsapp_answer_list(id, called);
    let at = "answers_go_to";
    Ok(Some(match list.await.map_err(broke)? {
        Some(list) if list.takes_rows => Ok(list),
        Some(list) => Err(takes_no_rows(&list.name)),
        None => Err(Refusal::at(at, format!("There is no list {called}."))),
    }))
}

/// The list with this name lets nobody add a row.
fn takes_no_rows(list: &str) -> Refusal {
    let why = format!("Answers can't go into {list}. Choose another list.");
    Refusal::at("answers_go_to", why).next("another list, or none to keep them in the chat")
}

/// Why a flow with this row can't have other screens.
fn cant_change(row: &WhatsAppFlow) -> Refusal {
    match row.fixed {
        true => Refusal::at(
            "name",
            "This flow has parts Blank can't change. Change it at Meta.",
        ),
        false => wont_work("name", &row.name),
    }
}

/// A column the list insists on and no question asks for, so that no answer becomes a row.
pub(super) fn not_asked_for(flow: &Flow, list: &WhatsAppAnswerList) -> Option<Refusal> {
    let asked = |column: &&String| {
        flow.questions()
            .any(|part| part.column.as_ref() == Some(*column))
    };
    let column = list.needed.iter().find(|column| !asked(column))?;
    let why = format!(
        "{} needs {column}, and no question asks for it. Answers won't become rows until one does.",
        list.name
    );
    let why =
        Refusal::at("answers_go_to", why).next(format!("a question with the column {column}"));
    Some(why.warning())
}

/// The columns that the list doesn't have yet, each once. One that it has, in other letters,
/// gets the letters of the list. Gives also what stands in columns nobody can write into.
fn new_columns(flow: &mut Flow, list: &WhatsAppAnswerList) -> (Vec<String>, Vec<Refusal>) {
    let (mut new, mut wrong): (Vec<String>, Vec<Refusal>) = Default::default();
    for (place, screen) in flow.screens.iter_mut().enumerate() {
        for (at, part) in screen.parts.iter_mut().enumerate() {
            let named = part.column.take().unwrap_or_default();
            let named = named.trim();
            if named.is_empty() {
                continue;
            }
            let same = |known: &&String| known.to_lowercase() == named.to_lowercase();
            let known = list.columns.iter().find(|known| *known == named);
            let known = known.or_else(|| list.columns.iter().chain(&new).find(same));
            let column = known.cloned().unwrap_or_else(|| named.to_string());
            if known.is_none() {
                new.push(column.clone());
            } else if !list.written.contains(&column) && !new.contains(&column) {
                let at = format!("screens.{place}.parts.{at}.column");
                let why = format!("Answers can't go into {column}. Choose another column.");
                wrong.push(Refusal::at(at, why));
            }
            part.column = Some(column);
        }
    }
    (new, wrong)
}

/// Whether a flow can have other screens. Meta doesn't change one that it stopped or that was
/// taken out of use, and Blank none that has more in it than it knows.
fn can_change(row: &WhatsAppFlow) -> bool {
    !row.fixed && !matches!(&*row.state, "stopped" | "deprecated")
}

async fn named(
    work: &Work,
    by: WhatsAppBy,
    name: &str,
) -> Result<Option<WhatsAppFlow>, Vec<Refusal>> {
    let found = work.db.whatsapp_flow_named(by, name);
    found.await.map_err(broke)
}

/// The flow that a function means.
async fn there(work: &Work, name: &str) -> Result<WhatsAppFlow, Vec<Refusal>> {
    let row = named(work, WhatsAppBy::Person, name.trim()).await?;
    row.ok_or_else(|| vec![no_flow()])
}

fn no_flow() -> Refusal {
    none_named("name", "flow")
}

fn now() -> i64 {
    unix_secs() as i64
}
