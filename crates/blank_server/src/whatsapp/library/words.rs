//! The words of the library: the guide of each part, and what its functions are for. What a
//! function takes stands in its type and is never written here again.

use std::{collections::BTreeMap, sync::LazyLock};

use blank_whatsapp::{Field, Listed, Reach, Shape};
use serde::Deserialize;
use serde_json::Value;

/// Where the library begins.
pub(super) const START: &str = include_str!("../../../manual/whatsapp/start.md");

/// One part of the library.
pub(super) struct Part {
    pub(super) name: &'static str,
    /// How its job is done.
    pub(super) guide: &'static str,
    /// The tables it works with, beside the ones of every part.
    pub(super) tables: &'static [&'static str],
    /// The words of its functions.
    words: &'static str,
}

macro_rules! parts {
    ($($name:literal: $tables:expr,)*) => {
        /// The parts, in the order of the first page.
        pub(super) const PARTS: &[Part] = &[$(Part {
            name: $name,
            guide: include_str!(concat!("../../../manual/whatsapp/", $name, ".md")),
            tables: &$tables,
            words: include_str!(concat!("../../../manual/whatsapp/", $name, ".json")),
        },)*];
    };
}

parts! {
    "chats": ["templates"],
    "templates": ["templates"],
    "campaigns": ["campaigns", "templates", "costs"],
    "calls": ["calls"],
    "flows": ["flows", "flow_answers"],
    "groups": ["groups", "group_members"],
    "selling": ["products", "payments"],
    "links": ["links"],
    "numbers": ["numbers", "costs", "message_days", "call_days"],
}

/// What is said of one function.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Words {
    does: String,
    /// What each field is for, by its name with those it stands in.
    fields: BTreeMap<String, String>,
    /// The fields only a form fills in. An agent is not told of them and can't use them.
    form: Vec<String>,
    pub(super) example: Value,
    gives: String,
    later: String,
    pub(super) today: OnToday,
}

/// What the row on Today says of a function that waits for a yes. `{people}` stands for what
/// the function found out, or what it was given, under that name; a sentence in which one
/// isn't known is left out.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct OnToday {
    pub(super) name: String,
    pub(super) plan: Vec<String>,
    /// In place of the plan when it is about several things.
    pub(super) many: Vec<String>,
    /// In place of the plan for what has this value in this field, such as another kind of
    /// link.
    pub(super) when: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

/// The words of each part, in the order of [`PARTS`].
static WORDS: LazyLock<Vec<BTreeMap<String, Words>>> = LazyLock::new(|| {
    let read = |part: &Part| {
        serde_json::from_str(part.words).unwrap_or_else(|error| {
            tracing::error!(part = part.name, %error, "the words of a part can't be read");
            BTreeMap::new()
        })
    };
    PARTS.iter().map(read).collect()
});

/// The part a function is in, and its words.
pub(super) fn of(function: &str) -> Option<(&'static Part, &'static Words)> {
    let mut parts = PARTS.iter().zip(WORDS.iter());
    parts.find_map(|(part, words)| Some((part, words.get(function)?)))
}

/// What an agent can give a function.
pub(super) fn takes(function: &Listed) -> Shape {
    let form = of(function.name).map(|(_, words)| words.form.as_slice());
    let form: Vec<&str> = form
        .unwrap_or_default()
        .iter()
        .map(String::as_str)
        .collect();
    (function.takes)(&form)
}

/// How far a function reaches.
fn reach(reach: Reach) -> &'static str {
    match reach {
        Reach::Looks => "Changes nothing.",
        Reach::Inside => {
            "Changes something here or at Meta that can be put back. No customer gets a message."
        }
        Reach::Person => "One person or one group gets a message.",
        Reach::Many => "Many people get a message, and it costs money.",
        Reach::Money => "Gives money back.",
        Reach::Final => "Can't be taken back.",
    }
}

/// Everything an agent is told of a function.
pub(super) fn describe(function: &Listed) -> String {
    let none = Words::default();
    let words = of(function.name).map_or(&none, |(_, words)| words);
    let mut said = format!("### {}\n{}", function.name, reach(function.reach));
    if !words.does.is_empty() {
        said += &format!(" {}", words.does);
    }
    said.push('\n');
    fields(&mut said, takes(function).fields(), "", words);
    if !words.example.is_null() {
        said += &format!("Example: {}\n", words.example);
    }
    if !words.gives.is_empty() {
        said += &format!("Gives: {}", words.gives);
        if !words.later.is_empty() {
            said += &format!(" Later: {}.", words.later);
        }
        said.push('\n');
    }
    said
}

/// Writes one line for each field, and under it those that stand in it.
fn fields(said: &mut String, here: &[Field], inside: &str, words: &Words) {
    for field in here {
        let path = format!("{inside}{}", field.name);
        *said += &"  ".repeat(path.split('.').count());
        *said += &format!("- {}", field.name);
        if !field.needed {
            *said += " (optional)";
        }
        *said += &format!(": {}", words.fields.get(&path).map_or("", String::as_str));
        if let Shape::OneOf(can_be) = field.shape {
            *said += &format!(" One of: {}.", can_be.join(", "));
        }
        said.push('\n');
        fields(said, field.shape.fields(), &format!("{path}."), words);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::whatsapp::library::today::can_wait;

    #[test]
    fn every_field_has_its_words_and_no_words_are_left_over() {
        let mut wrong = Vec::new();
        for function in &blank_whatsapp::FUNCTIONS {
            let name = function.name;
            let Some((_, words)) = of(name) else {
                wrong.push(format!("{name} is in no part"));
                continue;
            };
            let takes = takes(function).paths();
            let without = takes
                .iter()
                .filter(|path| !words.fields.contains_key(*path));
            wrong.extend(without.map(|path| format!("{name}: {path} has no words")));
            let left = words.fields.keys().filter(|path| !takes.contains(path));
            wrong.extend(left.map(|path| format!("{name}: there is no {path}")));
            if words.today.plan.is_empty() == can_wait(function) {
                wrong.push(format!(
                    "{name}: a row on Today needs its words, and no other does"
                ));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        let said: usize = WORDS.iter().map(BTreeMap::len).sum();
        assert_eq!(said, blank_whatsapp::FUNCTIONS.len());
    }
}
