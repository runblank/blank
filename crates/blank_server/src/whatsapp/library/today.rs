//! What waits for a person's yes, and what happens when they give it. How far a function
//! reaches decides it, here and nowhere else: one message to one person goes at once, and
//! what reaches many people, gives money back or can't be undone waits on Today.

use std::sync::Arc;

use blank_db::{Database, DecisionOutcome, WhatsAppDecision, WhatsAppRefused, WhatsAppWaiting};
use blank_whatsapp::{Listed, Money, Reach, Refusal};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::words;
use crate::{
    shared::{Caller, Shared},
    whatsapp::functions::{self, By, RUNS, Step, Work, broke},
};

/// A function that waits on Today, as its row keeps it.
#[derive(Deserialize, Serialize)]
struct Waiting {
    name: String,
    with: Value,
    /// What it said it would do when it was put there.
    would: Value,
    /// What takes it back. Without one there is no undo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    undo: Option<Undo>,
}

#[derive(Deserialize, Serialize)]
struct Undo {
    name: String,
    with: Value,
}

/// Whether a function waits for a yes when an agent asks for it.
pub(super) fn waits(function: &Listed) -> bool {
    match function.reach {
        Reach::Looks | Reach::Inside | Reach::Person => false,
        Reach::Many | Reach::Money | Reach::Final => true,
    }
}

/// What takes a function back once it is done: a campaign that goes out later can still be
/// called off.
fn undo(name: &str, with: &Value) -> Option<Undo> {
    let (name, with) = match name {
        "start_campaign" if with["at"].is_string() => {
            let with = json!({ "campaign": with["campaign"], "do": "move to drafts" });
            ("change_campaign", with)
        }
        _ => return None,
    };
    let name = name.to_string();
    RUNS.contains(&name.as_str()).then_some(Undo { name, with })
}

/// Puts a function that was checked on Today. Gives the row's number.
pub(super) async fn put(
    work: &Work,
    function: &Listed,
    with: Value,
    would: Value,
) -> Result<i64, Vec<Refusal>> {
    let card = card(function.name, &with, &would);
    let waiting = Waiting {
        name: function.name.to_string(),
        undo: undo(function.name, &with),
        with,
        would,
    };
    let function = json!(waiting).to_string();
    let actor = format!("ai:{}", work.shared.agent());
    let row = work
        .db
        .add_whatsapp_waiting(actor, card.to_string(), function);
    row.await.map_err(broke)
}

/// What the row says. Everything in it is from the call and from what Blank itself found
/// out, and nothing is the agent's own word for it.
fn card(name: &str, with: &Value, would: &Value) -> Value {
    let none = words::OnToday::default();
    let today = words::of(name).map_or(&none, |(_, words)| &words.today);
    // How many things it is about: the call names them one by one.
    let given = with.as_object().into_iter().flat_map(|with| with.values());
    let count = given
        .filter_map(|value| Some(value.as_array()?.len()))
        .max()
        .unwrap_or(1);
    let plan = match count > 1 && !today.many.is_empty() {
        true => &today.many,
        false => &today.plan,
    };
    let plan = plan
        .iter()
        .map(|said| said.replace("{count}", &thousands(count as u64)));
    let plan: Vec<String> = plan.filter_map(|said| filled(&said, with, would)).collect();
    let name = today.name.split(", ");
    let name: Vec<String> = name.filter_map(|said| filled(said, with, would)).collect();
    let mut card = json!({
        "name": name.join(", "),
        "plan": plan.join(" "),
    });
    if count > 1 {
        card["count"] = json!(count);
    }
    if let Ok(cost) = Money::deserialize(&would["cost"]) {
        card["amount"] = json!(cost.to_string());
    }
    card
}

/// A sentence with what Blank found out, or what the call said, in place of each `{name}`.
/// Nothing when one of them isn't known.
fn filled(sentence: &str, with: &Value, would: &Value) -> Option<String> {
    let mut pieces = sentence.split('{');
    let mut said = pieces.next().unwrap_or_default().to_string();
    for piece in pieces {
        let (name, rest) = piece.split_once('}')?;
        let known = [would, with]
            .into_iter()
            .find_map(|known| written(&known[name]))?;
        said += &known;
        said += rest;
    }
    Some(said)
}

/// A value as a person reads it. A list is its names.
fn written(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => number
            .as_i64()
            .map(|number| thousands(number.unsigned_abs())),
        Value::Array(names) => {
            let names: Vec<&str> = names.iter().filter_map(Value::as_str).collect();
            Some(names.join(", "))
        }
        money => Money::deserialize(money)
            .ok()
            .map(|money| money.to_string()),
    }
}

/// A whole number with a comma after each thousand.
fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut written = String::new();
    for (place, digit) in digits.chars().enumerate() {
        if place > 0 && (digits.len() - place).is_multiple_of(3) {
            written.push(',');
        }
        written.push(digit);
    }
    written
}

/// Carries out what a person decided about a row that stands for a function. Nothing when it
/// stands for something else.
pub(crate) async fn decide(
    shared: &Arc<Shared>,
    caller: &Caller,
    db: &Database,
    id: i64,
    decision: WhatsAppDecision,
) -> anyhow::Result<Option<DecisionOutcome>> {
    let Some(person) = &caller.person else {
        return Ok(None);
    };
    let waiting = match db.take_whatsapp_waiting(id, decision).await? {
        WhatsAppWaiting::Other => return Ok(None),
        WhatsAppWaiting::Decided => anyhow::bail!("row {id} on Today was decided before"),
        WhatsAppWaiting::Taken(waiting) => waiting,
    };
    let work = Work {
        shared: shared.clone(),
        person: person.clone(),
        db: db.clone(),
        by: By::Hand,
    };
    let refused = match serde_json::from_str::<Waiting>(&waiting) {
        Ok(waiting) => carry_out(&work, waiting, decision).await.err(),
        Err(error) => {
            tracing::error!(id, %error, "a function on Today can't be read");
            Some(WhatsAppRefused::OutOfDate)
        }
    };
    Ok(Some(db.whatsapp_decided(id, decision, refused).await?))
}

/// Runs the function of a row, or the one that takes it back.
async fn carry_out(
    work: &Work,
    waiting: Waiting,
    decision: WhatsAppDecision,
) -> Result<(), WhatsAppRefused> {
    let (name, with) = match (decision, waiting.undo) {
        (WhatsAppDecision::Approve, _) => {
            let now = functions::run(work, &waiting.name, waiting.with.clone(), Step::Check);
            let now = now.await.map_err(said)?.would.unwrap_or_default();
            if reaches_further(&waiting.would, &now) {
                return Err(WhatsAppRefused::OutOfDate);
            }
            (waiting.name, waiting.with)
        }
        (WhatsAppDecision::Undo, Some(undo)) => (undo.name, undo.with),
        (WhatsAppDecision::Undo, None) => return Err(WhatsAppRefused::OutOfDate),
    };
    functions::run(work, &name, with, Step::Do)
        .await
        .map(drop)
        .map_err(said)
}

/// Whether more people would get it, or it would cost more, than the row said.
fn reaches_further(then: &Value, now: &Value) -> bool {
    let more = |at: &str| {
        let (then, now) = (then.pointer(at), now.pointer(at));
        now.and_then(Value::as_i64) > then.and_then(Value::as_i64)
    };
    more("/people") || more("/cost/amount")
}

fn said(refusals: Vec<Refusal>) -> WhatsAppRefused {
    let stops = refusals.into_iter().filter(|refusal| !refusal.warns);
    let why: Vec<String> = stops.map(|refusal| refusal.why).collect();
    WhatsAppRefused::Because(why.join(" "))
}

/// Once the workspace is open, lets go of what was being carried out when Blank stopped.
pub(crate) async fn start_on_open(shared: Arc<Shared>) {
    let mut watch = shared.workspace_watch();
    let db = loop {
        if let Some(db) = shared.database() {
            break db;
        }
        if watch.changed().await.is_err() {
            return;
        }
    };
    if let Err(error) = db.let_go_of_whatsapp_waiting().await {
        tracing::warn!(reason = %format!("{error:#}"), "what waits on Today could not be let go of");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_says_what_blank_found_out() {
        let with = json!({ "names": ["holi_offer"], "language": "Hindi" });
        let in_hindi = card("delete_template", &with, &json!({}));
        assert_eq!(in_hindi["name"], "holi_offer, Hindi");
        let card = |names: Value| card("delete_template", &json!({ "names": names }), &json!({}));
        let one = card(json!(["holi_offer"]));
        assert_eq!(one["name"], "holi_offer");
        assert!(
            one["plan"]
                .as_str()
                .unwrap()
                .starts_with("This deletes the template for good.")
        );
        let two = card(json!(["holi_offer", "diwali_offer"]));
        assert_eq!(two["name"], "holi_offer, diwali_offer");
        assert!(
            two["plan"]
                .as_str()
                .unwrap()
                .starts_with("This deletes 2 templates for good.")
        );
        let would = json!({ "people": 1939, "cost": { "amount": 9667, "currency": "INR" } });
        let plan = "To {people} people for {cost}.";
        let said = filled(plan, &json!({ "people": "the agent's" }), &would);
        assert_eq!(said.as_deref(), Some("To 1,939 people for ₹96.67."));
        assert_eq!(filled(plan, &json!({}), &json!({ "people": 2 })), None);
    }

    #[test]
    fn a_row_that_would_reach_further_than_it_said_is_out_of_date() {
        let then = json!({ "people": 112, "cost": { "amount": 9667, "currency": "INR" } });
        assert!(!reaches_further(&then, &then));
        assert!(!reaches_further(
            &then,
            &json!({ "people": 111, "cost": { "amount": 9581 } })
        ));
        assert!(reaches_further(
            &then,
            &json!({ "people": 400, "cost": { "amount": 9667 } })
        ));
        assert!(reaches_further(
            &then,
            &json!({ "people": 112, "cost": { "amount": 9668 } })
        ));
        assert!(!reaches_further(&json!({}), &json!({ "names": ["a"] })));
    }
}
