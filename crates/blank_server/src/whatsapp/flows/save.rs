//! Saving a draft of a flow. Meta hears of it once the flow is published, so one that is out
//! goes on as it is while somebody changes it.

use blank_db::{Stored, WhatsAppBy, WhatsAppFlow};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{Flow, NO_NAME, Refusal, SaveFlow, SavedFlow, rules};
use serde_json::{Value, json};

use super::{flow, list, new_columns, now};
use crate::whatsapp::{
    files::wont_work,
    functions::{Answer, By, Came, Step, Work, broke, not_allowed},
    news,
};

/// The flow that is changed, the draft that replaces it, and the id of its list.
struct Draft {
    before: Option<WhatsAppFlow>,
    flow: Flow,
    list: Option<String>,
}

pub(in crate::whatsapp) async fn save_flow(
    work: &Work,
    with: SaveFlow,
    step: Step,
) -> Answer<SaveFlow> {
    let by_agent = matches!(work.by, By::Agent { .. });
    let was = with.was.clone();
    let mut made = with.flow();
    made.name = made.name.trim().to_string();
    // A form says which one it changes. An agent changes the one that has the name.
    let before = match was.as_deref().or(by_agent.then_some(&made.name)) {
        Some(name) => named(work, WhatsAppBy::Person, name).await?,
        None => None,
    };
    if let (Some(was), None) = (&was, &before) {
        return Err(vec![Refusal::new(format!("There is no flow {was}."))]);
    }
    if let Some(row) = before.as_ref().filter(|row| !can_change(row)) {
        let why = wont_work("name", &row.name).next("another name");
        return Err(vec![why]);
    }
    if by_agent {
        made.name_buttons();
        if let Some(row) = &before {
            keep_words(&mut made, row);
        }
    } else if made.name.is_empty() {
        made.name = no_name(work, before.as_ref()).await?;
    }
    made.settle();
    let there = named(work, WhatsAppBy::Blank, &made.name).await?;
    let same = |there: &WhatsAppFlow| before.as_ref().is_some_and(|row| row.name == there.name);
    let taken = there.is_some_and(|there| !same(&there));

    let known = before.as_ref().and_then(|row| {
        let same = row.answers_go_to == made.answers_go_to;
        row.list.as_deref().filter(|_| same)
    });
    let (mut not_there, mut list_id, mut columns) = (Vec::new(), None, Vec::new());
    match list(work, &made, known).await? {
        Some(Ok(list)) => {
            (columns, not_there) = new_columns(&mut made, &list);
            made.answers_go_to = Some(list.name);
            list_id = Some(list.id);
        }
        Some(Err(why)) => not_there.push(why),
        None => {}
    }
    let mut found = rules::flow::check(&made, taken);
    found.extend(not_there);
    let (warned, mistakes): (Vec<_>, Vec<_>) = found.into_iter().partition(|no| no.warns);
    // Without a name of its own it could not be found again.
    if mistakes.iter().any(|no| no.at.as_deref() == Some("name")) {
        return Err(mistakes);
    }
    let saved = SavedFlow {
        draft: made.clone(),
        mistakes,
        new_columns: columns,
    };
    if step == Step::Check {
        return Ok((Came::Would(json!(saved)), warned));
    }

    let new = before.is_none();
    let draft = Draft {
        before,
        flow: made,
        list: list_id,
    };
    put(work, draft).await?;
    let counts: &[Part] = if new { &[Part::Standing] } else { &[] };
    news::changed(&work.shared, &[&[Part::Flows], counts].concat(), None);
    Ok((Came::Done(saved), warned))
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

/// What the message says stays when an agent says nothing of it.
fn keep_words(flow: &mut Flow, row: &WhatsAppFlow) {
    for (said, known) in [(&mut flow.text, &row.text), (&mut flow.label, &row.button)] {
        if said.trim().is_empty() {
            said.clone_from(known);
        }
    }
}

/// A name for a draft that has none yet. A second one gets a number.
async fn no_name(work: &Work, before: Option<&WhatsAppFlow>) -> Result<String, Vec<Refusal>> {
    let mut name = NO_NAME.to_string();
    for number in 2.. {
        let there = named(work, WhatsAppBy::Blank, &name).await?;
        if there.is_none_or(|there| before.is_some_and(|row| row.name == there.name)) {
            break;
        }
        name = format!("{NO_NAME} {number}");
    }
    Ok(name)
}

/// Writes it down as the person.
async fn put(work: &Work, draft: Draft) -> Result<(), Vec<Refusal>> {
    let Draft {
        before,
        flow: made,
        list,
    } = draft;
    let (by, at) = (WhatsAppBy::Person, now());
    let write = move |row: &mut WhatsAppFlow| {
        let same = flow(row) == made;
        let screens = made.screens.iter().map(|screen| json!(screen));
        row.screens = Stored(screens.collect::<Vec<Value>>());
        row.name = made.name;
        row.answers_go_to = made.answers_go_to;
        row.list = list;
        row.text = made.text;
        row.button = made.label;
        if same && !row.state.is_empty() {
            return;
        }
        row.edited_at = at;
        if row.state != "draft" {
            row.state = "draft".to_string();
            row.state_at = at;
        }
    };
    let Some(before) = before else {
        let mut row = WhatsAppFlow::default();
        write(&mut row);
        let added = work.db.add_whatsapp_row(by, row).await;
        return added.map(drop).map_err(broke);
    };
    let changed = work.db.change_whatsapp_row(by, &[&before.name], write);
    changed.await.map_err(broke)?.ok_or_else(not_allowed)?;
    Ok(())
}
