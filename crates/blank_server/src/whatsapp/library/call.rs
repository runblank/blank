//! One call to a function: whether it has the shape the function takes, and what an agent is
//! told of what came of it.

use blank_whatsapp::{FUNCTIONS, Listed, Refusal, Shape, function};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::words;
use crate::whatsapp::functions::{Outcome, RUNS};

/// What `whatsapp_check` and `whatsapp_do` take.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Call {
    pub(super) name: String,
    #[serde(default)]
    pub(super) with: Value,
    /// When it should run, as an agent writes a time. Without one it runs at once, or as soon
    /// as a person says yes.
    #[serde(default)]
    pub(super) at: Option<String>,
    /// What the row on Today says of a function with a time that Blank has no words for.
    #[serde(default)]
    pub(super) card: Option<Value>,
}

/// The function a call names, when it runs and can take what it is given.
pub(super) fn checked(call: &Call) -> Result<&'static Listed, Value> {
    let name = call.name.as_str();
    let Some(function) = function(name) else {
        let why = format!("There is no function named {name}.");
        return Err(no(&why, &format!("one of: {}", alike(name).join(", "))));
    };
    if !RUNS.contains(&name) {
        let why = format!("{name} isn't there yet.");
        return Err(no(&why, "tell the person that Blank can't do this yet"));
    }
    match wrong(&call.with, &words::takes(function), "") {
        Some(why) => Err(no(&why, &put_right(name))),
        None => Ok(function),
    }
}

/// What helps after a call of the wrong shape.
fn put_right(name: &str) -> String {
    let example = words::of(name).map(|(_, words)| &words.example);
    match example {
        Some(example) => format!("the same call put right. Example: {example}"),
        None => "the same call put right".to_string(),
    }
}

/// The functions that run and share a word with this name, or all that run.
fn alike(name: &str) -> Vec<&'static str> {
    let runs = FUNCTIONS
        .iter()
        .map(|function| function.name)
        .filter(|runs| RUNS.contains(runs));
    let (alike, others): (Vec<&str>, Vec<&str>) =
        runs.partition(|runs| runs.split('_').any(|word| name.contains(word)));
    if alike.is_empty() { others } else { alike }
}

/// The first thing about a value that its shape doesn't allow, in words.
pub(in crate::whatsapp) fn wrong(value: &Value, shape: &Shape, at: &str) -> Option<String> {
    let here = if at.is_empty() { "with" } else { at };
    match shape {
        Shape::Free => None,
        Shape::Text if value.is_string() => None,
        Shape::Text => Some(format!("{here} has to be text.")),
        Shape::Number if value.is_number() => None,
        Shape::Number => Some(format!("{here} has to be a number.")),
        Shape::YesNo if value.is_boolean() => None,
        Shape::YesNo => Some(format!("{here} has to be true or false.")),
        Shape::OneOf(words) if value.as_str().is_some_and(|word| words.contains(&word)) => None,
        Shape::OneOf(words) => Some(format!("{here} can be: {}.", words.join(", "))),
        Shape::List(inner) => {
            let Some(things) = value.as_array() else {
                return Some(format!("{here} has to be a list."));
            };
            let mut things = things.iter().enumerate();
            things.find_map(|(n, thing)| wrong(thing, inner, &format!("{here}[{}]", n + 1)))
        }
        Shape::Fields(fields) => {
            let Some(given) = value.as_object() else {
                return Some(format!("{here} has to be an object."));
            };
            let named = |name: &String| fields.iter().any(|field| field.name == name);
            if let Some(unknown) = given.keys().find(|name| !named(name)) {
                let takes: Vec<&str> = fields.iter().map(|field| field.name).collect();
                let takes = takes.join(", ");
                return Some(format!("{here} has no field {unknown}. It takes: {takes}."));
            }
            fields.iter().find_map(|field| {
                let at = match at {
                    "" => field.name.to_string(),
                    at => format!("{at}.{}", field.name),
                };
                match given.get(field.name) {
                    None | Some(Value::Null) if field.needed => Some(format!("{at} is missing.")),
                    None | Some(Value::Null) => None,
                    Some(value) => wrong(value, &field.shape, &at),
                }
            })
        }
    }
}

/// A no, with what to do instead.
pub(super) fn no(why: &str, instead: &str) -> Value {
    json!({ "refused": why, "instead": instead })
}

/// Everything that stands in the way, each with what to do instead.
pub(super) fn refused(refusals: &[Refusal]) -> Value {
    let one = |refusal: &Refusal| {
        let mut said = Map::from_iter([("refused".to_string(), json!(refusal.why))]);
        if let Some(at) = &refusal.at {
            said.insert("field".into(), json!(at));
        }
        if let Some(next) = &refusal.next {
            said.insert("instead".into(), json!(next));
        }
        Value::Object(said)
    };
    // What only warns is not what stops it.
    let stops = refusals.iter().filter(|refusal| !refusal.warns).map(one);
    match stops.collect::<Vec<_>>().as_slice() {
        [only] => only.clone(),
        all => json!({ "refused": all }),
    }
}

/// What came of a function, or would come of it.
pub(super) fn came(outcome: Outcome) -> Map<String, Value> {
    let mut said = Map::new();
    if let Some(done) = outcome.done {
        said.insert("done".into(), done);
    }
    if let Some(would) = outcome.would {
        said.insert("would".into(), would);
    }
    if !outcome.warned.is_empty() {
        let notes: Vec<&str> = outcome.warned.iter().map(|one| one.why.as_str()).collect();
        said.insert("note".into(), json!(notes));
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn said(name: &str, with: Value, why: Option<&str>) {
        let function = function(name).unwrap();
        let found = wrong(&with, &words::takes(function), "");
        assert_eq!(found.as_deref(), why);
    }

    #[test]
    fn a_call_of_the_wrong_shape_says_where() {
        for function in &FUNCTIONS {
            let (_, words) = words::of(function.name).unwrap();
            said(function.name, words.example.clone(), None);
        }
        let list = json!({"button": "See", "sections": [{"options": [{"note": "x"}]}]});
        said(
            "send_message",
            json!({"to": "c_1", "add": {"list": list}}),
            Some("add.list.sections[1].options[1].name is missing."),
        );
        said(
            "mark_message",
            json!({"message": "m_1", "do": "smile"}),
            Some("do can be: react, take reaction off, pin, unpin."),
        );
        // What only a form fills in is no field for an agent.
        let form = json!({"to": "c_1", "content": {}});
        let why = "with has no field content. It takes: to, from, text, reply_to, add.";
        said("send_message", form, Some(why));
    }
}
