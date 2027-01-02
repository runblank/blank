//! What waits for a person's yes, and what happens when they give it. How far a function
//! reaches decides it, here and nowhere else: one message to one person goes at once, and
//! what reaches many people, gives money back or can't be undone waits on Today.

use std::sync::Arc;

use blank_db::{
    ActionEnd, Database, DecisionOutcome, WHATSAPP_ABOUT, WhatsAppDecision, WhatsAppRefused,
    WhatsAppWaiting,
};
use blank_whatsapp::{
    ChangeCampaign, Function, Listed, Money, Reach, Refusal, SendGroupLink, function,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::words;
use crate::{
    person::Person,
    shared::{Caller, Shared},
    whatsapp::{
        functions::{self, By, Outcome, RUNS, Step, Work, broke},
        meta::NOT_REACHED,
    },
};

/// A function that waits on Today, as its row keeps it.
#[derive(Deserialize, Serialize)]
struct Waiting {
    name: String,
    with: Value,
    /// What it said it would do when it was put there.
    would: Value,
    /// Everything it was about then. Without it a yes counts for nothing.
    #[serde(default)]
    about: Value,
    /// What takes it back. Without one there is no undo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    undo: Option<Undo>,
}

#[derive(Deserialize, Serialize)]
struct Undo {
    name: String,
    with: Value,
}

/// Whether a function waits for a yes when an agent asks for it with these fields.
pub(super) fn waits(function: &Listed, with: &Value) -> bool {
    match function.reach {
        Reach::Many | Reach::Money | Reach::Final => true,
        Reach::Looks | Reach::Inside | Reach::Person => match function.name {
            // It goes to everybody who hasn't got it yet.
            ChangeCampaign::NAME => with["do"] == "resume",
            SendGroupLink::NAME => with["to"].as_array().is_some_and(|to| to.len() > 1),
            _ => false,
        },
    }
}

/// The table with what a function is about.
fn table(function: &Listed) -> &'static str {
    match function.name {
        SendGroupLink::NAME => "whatsapp.groups",
        _ => function.needs.0,
    }
}

/// Runs a function at once. What a row on Today could be about isn't changed while such a row
/// is written or carried out.
pub(in crate::whatsapp) async fn run(
    work: &Work,
    name: &str,
    with: Value,
    step: Step,
) -> Result<Outcome, Vec<Refusal>> {
    let changes = function(name).is_some_and(|function| {
        let (table, _) = function.needs;
        WHATSAPP_ABOUT.iter().any(|(of, _)| *of == table)
    });
    let _waits = match changes && step == Step::Do {
        true => Some(work.shared.whatsapp.decided.read().await),
        false => None,
    };
    functions::run(work, name, with, step).await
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

/// What the function with these fields is about now, in full.
async fn about(work: &Work, function: &Listed, with: &Value) -> Result<Value, Vec<Refusal>> {
    let about = work.db.whatsapp_about(table(function), with).await;
    let about = about.map_err(broke)?;
    about.ok_or_else(|| {
        tracing::error!(function = function.name, "what a row is about wasn't found");
        vec![Refusal::new(blank_db::NOT_SAVED)]
    })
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
        about: about(work, function, &with).await?,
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
    let when = today.when.iter().find_map(|(field, plans)| {
        let value = would[field].as_str().or_else(|| with[field].as_str())?;
        plans.get(value)
    });
    let many = Some(&today.many).filter(|many| count > 1 && !many.is_empty());
    let plan = when.or(many).unwrap_or(&today.plan);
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
    let refused = run_waiting(shared, person, db, id, &waiting, decision).await;
    let refused = refused.err();
    Ok(Some(db.whatsapp_decided(id, decision, refused).await?))
}

/// Runs the function of a row whose time has come, and says how it ended.
pub(crate) async fn run_due(
    shared: &Arc<Shared>,
    person: &Arc<Person>,
    db: &Database,
    id: i64,
    waiting: &str,
) -> ActionEnd {
    let decision = WhatsAppDecision::Approve;
    match run_waiting(shared, person, db, id, waiting, decision).await {
        Ok(()) => ActionEnd::Done,
        Err(refused) => ActionEnd::Failed {
            again: matches!(&refused, WhatsAppRefused::Because(why) if why == NOT_REACHED),
            why: refused.kept(),
        },
    }
}

/// Does what was decided about a row that was taken.
async fn run_waiting(
    shared: &Arc<Shared>,
    person: &Arc<Person>,
    db: &Database,
    id: i64,
    waiting: &str,
    decision: WhatsAppDecision,
) -> Result<(), WhatsAppRefused> {
    let work = Work {
        shared: shared.clone(),
        person: person.clone(),
        db: db.clone(),
        by: By::Hand,
    };
    let waiting = serde_json::from_str::<Waiting>(waiting).map_err(|error| {
        tracing::error!(id, %error, "a function on Today can't be read");
        WhatsAppRefused::OutOfDate
    })?;
    carry_out(&work, waiting, decision).await
}

/// Runs the function of a row, or the one that takes it back.
async fn carry_out(
    work: &Work,
    waiting: Waiting,
    decision: WhatsAppDecision,
) -> Result<(), WhatsAppRefused> {
    let _stays = work.shared.whatsapp.decided.write().await;
    let (name, with) = match (decision, waiting.undo) {
        (WhatsAppDecision::Approve, _) => {
            let now = functions::run(work, &waiting.name, waiting.with.clone(), Step::Check);
            let now = now.await.map_err(said)?.would.unwrap_or_default();
            let function = function(&waiting.name).ok_or(WhatsAppRefused::OutOfDate)?;
            let is_about = about(work, function, &waiting.with).await.map_err(said)?;
            if is_about != waiting.about || does_else(&waiting.would, &now) {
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

/// Whether it would now do anything else than the row said. Fewer people may get it and it may
/// cost less, and what moves by itself doesn't count.
fn does_else(then: &Value, now: &Value) -> bool {
    let fields = |would: &Value| would.as_object().cloned().unwrap_or_default();
    let (then, now) = (fields(then), fields(now));
    let mut named = then.keys().chain(now.keys());
    named.any(|name| {
        let of = |would: &Map<String, Value>| would.get(name).cloned().unwrap_or_default();
        let (then, now) = (of(&then), of(&now));
        match name.as_str() {
            "left_out" | "days" | "goes_out_at" | "sent" => false,
            "people" | "waiting" => now.as_i64() > then.as_i64(),
            "cost" => {
                now["currency"] != then["currency"]
                    || now["amount"].as_i64() > then["amount"].as_i64()
            }
            _ => then != now,
        }
    })
}

fn said(refusals: Vec<Refusal>) -> WhatsAppRefused {
    let stops = refusals.into_iter().filter(|refusal| !refusal.warns);
    let why: Vec<String> = stops.map(|refusal| refusal.why).collect();
    WhatsAppRefused::Because(why.join(" "))
}

/// Whether a function waits for a yes with some fields at least.
#[cfg(test)]
pub(super) fn can_wait(function: &Listed) -> bool {
    waits(
        function,
        &json!({ "do": "resume", "to": ["one", "another"] }),
    )
}

#[cfg(test)]
mod tests {
    use blank_whatsapp::FUNCTIONS;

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
        let with = json!({ "kind": "link", "name": "Service sticker" });
        let opens = |opens: &str| json!({ "opens": opens });
        let link = |to: &str| super::card("remove_link", &with, &opens(to));
        assert_ne!(link("call")["plan"], link("chat")["plan"]);
        let would = json!({ "people": 1939, "cost": { "amount": 9667, "currency": "INR" } });
        let plan = "To {people} people for {cost}.";
        let said = filled(plan, &json!({ "people": "the agent's" }), &would);
        assert_eq!(said.as_deref(), Some("To 1,939 people for ₹96.67."));
        assert_eq!(filled(plan, &json!({}), &json!({ "people": 2 })), None);
        let budget = json!({ "amount": 500_000, "currency": "INR" });
        let daily = json!({
            "people": 111, "cost": budget, "charges": "each day until its end",
            "until": "January 31, 2027",
        });
        assert_eq!(
            super::card("start_campaign", &json!({}), &daily)["plan"],
            "Send to 111. Meta charges about ₹5,000 a day until January 31, 2027."
        );
    }

    #[test]
    fn a_row_that_would_do_anything_else_is_out_of_date() {
        let then = json!({
            "people": 112, "cost": { "amount": 9667, "currency": "INR" }, "left_out": 3,
            "each_day": false,
        });
        let now = |name: &str, value: Value| {
            let mut now = then.clone();
            now[name] = value;
            does_else(&then, &now)
        };
        let cost = |amount: i64, currency: &str| json!({ "amount": amount, "currency": currency });
        assert!(!now("people", json!(111)));
        assert!(!now("cost", cost(9581, "INR")));
        assert!(!now("left_out", json!(4)));
        assert!(now("people", json!(113)));
        assert!(now("cost", cost(9668, "INR")));
        assert!(now("cost", cost(9667, "USD")));
        assert!(now("each_day", json!(true)));
        assert!(now("until", json!("January 31")));
        assert!(does_else(&json!({}), &json!({ "names": ["a"] })));
    }

    #[test]
    fn what_reaches_many_waits() {
        let waits = |name: &str, with: Value| waits(function(name).unwrap(), &with);
        assert!(waits("change_campaign", json!({ "do": "resume" })));
        assert!(!waits("change_campaign", json!({ "do": "pause" })));
        assert!(waits(
            "send_group_link",
            json!({ "to": ["one", "another"] })
        ));
        assert!(!waits("send_group_link", json!({ "to": ["one"] })));
        assert!(!waits("send_message", json!({ "to": "one" })));
    }

    #[test]
    fn every_row_knows_what_it_is_about() {
        for function in FUNCTIONS.iter().filter(|function| can_wait(function)) {
            let table = table(function);
            let known = WHATSAPP_ABOUT.iter().any(|(of, _)| *of == table);
            assert!(known, "{}", function.name);
        }
    }
}
