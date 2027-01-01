//! What waits for a person's yes, and what happens when they give it. How far a function
//! reaches decides it, here and nowhere else: one message to one person goes at once, and
//! what reaches many people, gives money back or can't be undone waits on Today.

use blank_whatsapp::{Listed, Money, Reach};
use serde::Deserialize;
use serde_json::{Value, json};

use super::words;

/// Whether a function waits for a yes when an agent asks for it.
pub(super) fn waits(function: &Listed) -> bool {
    match function.reach {
        Reach::Looks | Reach::Inside | Reach::Person => false,
        Reach::Many | Reach::Money | Reach::Final => true,
    }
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
    let mut card = json!({
        "name": filled(&today.name, with, would).unwrap_or_default(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_says_what_blank_found_out() {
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
}
