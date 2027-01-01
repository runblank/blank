//! Publishing a flow. There is no review: Meta says at once what is wrong with it.

use blank_core::FieldKind;
use blank_db::{Stored, WhatsAppAnswerList, WhatsAppBy, WhatsAppFlow, WhatsAppNewColumn};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    AnswerKind, Flow, FlowAtMeta, FlowPart, FlowPartKind, FlowStands, PublishFlow, Refusal, Stands,
    flow_mistakes,
    refusals::{business::flows_need_verifying, to_fix},
    rules,
};
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{
    can_change, cant_change, copy, flow, list, new_columns, not_asked_for, now, pictures,
    takes_no_rows, there,
};
use crate::whatsapp::{
    files::wont_work,
    functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
    meta::{Meta, MetaError},
    news,
};

/// Meta's number for something it can't take as it is, such as a name that another flow has.
const NOT_LIKE_THIS: i64 = 100;

/// What kind of flow it is, as Meta wants to know it. Nothing depends on it.
const CATEGORY: &str = "OTHER";

pub(in crate::whatsapp) async fn publish_flow(
    work: &Work,
    with: PublishFlow,
    step: Step,
) -> Answer<PublishFlow> {
    let before = there(work, &with.name).await?;
    let state = FlowStands::of(&before.state);
    if matches!(state, FlowStands::Published | FlowStands::SlowedDown) {
        return Ok((stands(&before, state, step), Vec::new()));
    }
    if before.fixed && state == FlowStands::Draft {
        return as_it_stands(work, &before, step).await;
    }
    if !can_change(&before) {
        return Err(vec![cant_change(&before)]);
    }
    let mut made = flow(&before);
    let (mut wrong, mut lists, mut new) = (Vec::new(), None, Vec::new());
    match list(work, &made, before.list.as_deref()).await? {
        Some(Ok(list)) => {
            (new, wrong) = new_columns(&mut made, &list);
            wrong.extend(not_asked_for(&made, &list));
            lists = Some(list);
        }
        Some(Err(why)) => wrong.push(why),
        None => {}
    }
    wrong.extend(rules::flow::check(&made, false));
    let read = pictures::read(work, &mut made);
    let inside = made.for_meta(&read);
    let (account, warned) = ready(work, wrong).await?;
    let Some(inside) = inside else {
        // A picture was lost since the flow was saved.
        return Err(vec![Refusal::at("screens", "Choose a JPG or PNG.")]);
    };
    let published = stands(&before, FlowStands::Published, step);
    if step == Step::Check {
        return Ok((published, warned));
    }

    allowed(work, &before.name).await?;
    let meta = Meta::of(&work.shared, &account).map_err(no)?;
    let id = at_meta(work, &meta, &account, &before, &inside, &made).await?;
    let change = match &lists {
        Some(list) if !new.is_empty() => Some(add_columns(work, &made, list, new).await?),
        _ => None,
    };
    if let Err(why) = go_live(&meta, &id).await {
        if let Some(change) = change {
            let undone = work.db.undo_migration(change, work.db.person()).await;
            undone.map_err(broke)?;
        }
        return Err(no(why));
    }
    is_out(work, &before, Some((made, lists.map(|list| list.id)))).await?;
    Ok((published, warned))
}

/// Publishes a flow that has more in it than Blank knows, the way Meta has it.
async fn as_it_stands(work: &Work, row: &WhatsAppFlow, step: Step) -> Answer<PublishFlow> {
    let Some(id) = &row.meta_id else {
        return Err(vec![wont_work("name", &row.name)]);
    };
    let (account, warned) = ready(work, Vec::new()).await?;
    if step == Step::Do {
        allowed(work, &row.name).await?;
        let meta = Meta::of(&work.shared, &account).map_err(no)?;
        go_live(&meta, id).await.map_err(no)?;
        is_out(work, row, None).await?;
    }
    Ok((stands(row, FlowStands::Published, step), warned))
}

fn stands(row: &WhatsAppFlow, state: FlowStands, step: Step) -> Came<Stands> {
    let stands = Stands {
        name: row.name.clone(),
        state: state.name().to_string(),
    };
    match step {
        Step::Check => Came::Would(json!(stands)),
        Step::Do => Came::Done(stands),
    }
}

/// Gives Meta's id of the account when nothing stands in the way of publishing, and what is
/// only a warning.
async fn ready(work: &Work, wrong: Vec<Refusal>) -> Result<(String, Vec<Refusal>), Vec<Refusal>> {
    let account = work.db.whatsapp_account(WhatsAppBy::Blank).await;
    let account = account.map_err(broke)?;
    let verified = account.filter(|account| account.verified_at.is_some());
    let mut found = Vec::new();
    found.extend(verified.is_none().then(flows_need_verifying));
    found.extend(with_count(wrong));
    let warned = nothing_stops(found)?;
    let account = verified.ok_or_else(|| vec![flows_need_verifying()])?;
    Ok((account.id, warned))
}

/// Lets Postgres say no before Meta hears of it.
async fn allowed(work: &Work, name: &str) -> Result<(), Vec<Refusal>> {
    let by = WhatsAppBy::Person;
    let may = work
        .db
        .change_whatsapp_row::<WhatsAppFlow>(by, &[name], |_| {});
    may.await.map_err(broke)?.map(drop).ok_or_else(not_allowed)
}

/// Keeps that a flow is published, and what it asks.
async fn is_out(
    work: &Work,
    before: &WhatsAppFlow,
    made: Option<(Flow, Option<String>)>,
) -> Result<(), Vec<Refusal>> {
    let edited_at = before.edited_at;
    let kept = keep(work, &before.name, move |row| {
        if let Some((made, list)) = made {
            row.asked = Stored(asked(row, &made, list));
        }
        row.state_at_meta = Some(FlowStands::Published.name().to_string());
        // Somebody may have changed it again meanwhile.
        if row.edited_at == edited_at {
            row.state = FlowStands::Published.name().to_string();
            row.state_at = now();
            row.why = None;
            row.edited_here = false;
        }
    });
    kept.await?;
    news::changed(&work.shared, &[Part::Flows, Part::Standing], None);
    Ok(())
}

fn no(why: MetaError) -> Vec<Refusal> {
    vec![why.refusal()]
}

/// Mistakes, after how many there are.
fn with_count(wrong: Vec<Refusal>) -> Vec<Refusal> {
    let mistakes = wrong.iter().filter(|no| !no.warns).count();
    let count = (mistakes > 0).then(|| to_fix(mistakes, "save_flow"));
    count.into_iter().chain(wrong).collect()
}

async fn keep(
    work: &Work,
    name: &str,
    change: impl FnOnce(&mut WhatsAppFlow) + Send + 'static,
) -> Result<(), Vec<Refusal>> {
    let by = WhatsAppBy::Blank;
    let changed = work.db.change_whatsapp_row(by, &[name], change);
    changed.await.map(drop).map_err(broke)
}

/// Gives Meta the flow as it is now, and Meta's id of it. What Meta finds wrong stands at its
/// part of the form.
async fn at_meta(
    work: &Work,
    meta: &Meta<'_>,
    account: &str,
    row: &WhatsAppFlow,
    inside: &Value,
    flow: &Flow,
) -> Result<String, Vec<Refusal>> {
    let known = match &row.meta_id {
        Some(id) => copy::at_meta(meta, id).await.map_err(no)?,
        None => None,
    };
    let (id, said) = match known {
        Some(known) => {
            if known.name != row.name {
                let name = json!({ "name": row.name });
                let named = meta.ask(Method::POST, &known.id, &name).await;
                named.map_err(no)?;
            }
            let said = meta.put_in_flow(&known.id, inside).await.map_err(no)?;
            (known.id, said)
        }
        None => {
            let (id, said) = make(work, meta, account, row, inside).await?;
            let new = id.clone();
            keep(work, &row.name, move |row| {
                row.meta_id = Some(new);
                let draft = || FlowStands::Draft.name().to_string();
                row.state_at_meta.get_or_insert_with(draft);
            })
            .await?;
            (id, said)
        }
    };
    match flow_mistakes(flow, &said) {
        none if none.is_empty() => Ok(id),
        wrong => Err(with_count(wrong)),
    }
}

/// Makes the flow at Meta. One with its name that Blank doesn't know is its own, from a time
/// when Meta's answer didn't arrive.
async fn make(
    work: &Work,
    meta: &Meta<'_>,
    account: &str,
    row: &WhatsAppFlow,
    inside: &Value,
) -> Result<(String, Value), Vec<Refusal>> {
    let with = json!({
        "name": row.name,
        "categories": [CATEGORY],
        "flow_json": inside.to_string(),
    });
    let path = format!("{account}/flows");
    let why = match meta.ask(Method::POST, &path, &with).await {
        Ok(said) => {
            let id = said["id"].as_str().map(str::to_string);
            return id
                .map(|id| (id, said))
                .ok_or_else(|| no(MetaError::NoAnswer));
        }
        Err(why) => why,
    };
    if !matches!(&why, MetaError::No(no) if no.number == NOT_LIKE_THIS) {
        return Err(no(why));
    }
    let all = copy::list(meta, account).await.map_err(no)?;
    let Some(same) = all.into_iter().find(|flow| flow.name == row.name) else {
        return Err(no(why));
    };
    let by = WhatsAppBy::Blank;
    let known = work.db.whatsapp_row_of_meta::<WhatsAppFlow>(by, &same.id);
    if known.await.map_err(broke)?.is_some() || same.stands != FlowStands::Draft {
        return Err(no(why));
    }
    let said = meta.put_in_flow(&same.id, inside).await.map_err(no)?;
    Ok((same.id, said))
}

/// Publishes it. When no answer comes, Meta is asked whether it did.
async fn go_live(meta: &Meta<'_>, id: &str) -> Result<(), MetaError> {
    let path = format!("{id}/publish");
    match meta.ask(Method::POST, &path, &json!({})).await {
        Ok(_) => Ok(()),
        Err(MetaError::NoAnswer) => match copy::at_meta(meta, id).await {
            Ok(Some(FlowAtMeta {
                stands: FlowStands::Published,
                ..
            })) => Ok(()),
            _ => Err(MetaError::NoAnswer),
        },
        Err(why) => Err(why),
    }
}

/// Gives the list the columns that the answers need, as the person. Gives the number of that
/// change.
async fn add_columns(
    work: &Work,
    flow: &Flow,
    list: &WhatsAppAnswerList,
    new: Vec<String>,
) -> Result<i64, Vec<Refusal>> {
    let title = match new.as_slice() {
        [one] => format!("New column: {one}"),
        [first @ .., last] => format!("New columns for {} and {last}", first.join(", ")),
        [] => String::new(),
    };
    let columns = new.into_iter().map(|name| {
        let mut parts = flow.questions();
        let part = parts.find(|part| part.column.as_ref() == Some(&name));
        let kind = part.map_or(FieldKind::Text, kind_of);
        WhatsAppNewColumn { name, kind }
    });
    let added = work
        .db
        .whatsapp_add_columns(&list.id, columns.collect(), title);
    let changed = added.await.map_err(broke)?;
    changed.ok_or_else(|| vec![takes_no_rows(&list.name)])
}

/// What a column holds that is made for the answers to a question.
fn kind_of(part: &FlowPart) -> FieldKind {
    match part.kind {
        FlowPartKind::DatePicker | FlowPartKind::Calendar => FieldKind::Date,
        FlowPartKind::OptIn => FieldKind::Flag,
        FlowPartKind::Photos | FlowPartKind::Documents => FieldKind::File,
        FlowPartKind::Paragraph => FieldKind::LongText,
        _ => match part.takes {
            AnswerKind::Number => FieldKind::Number,
            AnswerKind::Email => FieldKind::Email,
            _ => FieldKind::Text,
        },
    }
}

/// Everything that customers may still be asked: the questions of this version and of those
/// before it, which some people still have open.
fn asked(row: &WhatsAppFlow, flow: &Flow, list: Option<String>) -> Map<String, Value> {
    let mut asked = row.asked.0.clone();
    let new = flow.asked().into_iter();
    asked.extend(new.map(|(name, mut asked)| {
        asked.list.clone_from(&list);
        (name, json!(asked))
    }));
    asked
}
