//! What an agent is told when it opens the library, or one part of it: how things stand now,
//! how the job is done, and the functions that run. What doesn't run yet is named as missing.

use blank_db::{Database, ReadOutcome};
use blank_whatsapp::{FUNCTIONS, Listed};
use serde_json::{Map, Value, json};

use super::{
    one_chat::reaches_one,
    words::{self, PARTS, Part},
};
use crate::whatsapp::functions::RUNS;

/// The most lines of one thing that stands now. The table has the rest.
const MOST_LINES: u32 = 40;

/// How things stand, for every part.
const NUMBERS: [(&str, &str); 2] = [
    (
        "numbers",
        "SELECT name || ': ' || state \
                || CASE WHEN on_phone THEN ', also on a phone' ELSE ', only in Blank' END \
                || coalesce(', until ' || stopped_until, '') \
                || coalesce('. ' || coalesce(problem, stopped_why), '') AS line \
           FROM whatsapp.numbers ORDER BY connected_at, name",
    ),
    (
        "people Meta lets you write to today",
        "SELECT CASE WHEN min(people_a_day) IS NULL THEN 'no limit' \
                     ELSE min(people_left_today) || ' of ' || min(people_a_day) END AS line \
           FROM whatsapp.numbers",
    ),
];

/// What else stands now, by the part that needs it.
fn more(part: &str) -> &'static [(&'static str, &'static str)] {
    match part {
        "chats" | "templates" | "campaigns" => &[(
            "active templates, the last used first",
            "SELECT name || ' (' || language || ', ' || category || ')' AS line \
               FROM whatsapp.templates WHERE state = 'active' \
              ORDER BY used_at DESC NULLS LAST, sent DESC, name, language",
        )],
        "flows" => &[(
            "published flows",
            "SELECT name AS line FROM whatsapp.flows WHERE state = 'published' ORDER BY name",
        )],
        "groups" => &[(
            "groups",
            "SELECT name || ' (' || id || ')' AS line FROM whatsapp.groups \
              WHERE state IN ('making', 'open') ORDER BY name",
        )],
        "selling" => &[(
            "payment accounts",
            "SELECT name || ': ' || state AS line FROM whatsapp.payment_accounts ORDER BY name",
        )],
        _ => &[],
    }
}

/// The functions of a part that run, in the order of the library.
fn running(part: &Part) -> impl Iterator<Item = &'static Listed> {
    let name = part.name;
    FUNCTIONS
        .iter()
        .filter(|function| RUNS.contains(&function.name))
        .filter(move |function| words::of(function.name).is_some_and(|(part, _)| part.name == name))
}

/// Whether a line of the first page is about a part in which nothing runs yet.
fn of_a_missing_part(line: &str) -> bool {
    let named = |part: &&Part| line.starts_with(&format!("| `{}` |", part.name));
    PARTS
        .iter()
        .find(named)
        .is_some_and(|part| running(part).next().is_none())
}

/// Names the functions a text speaks of, or that belong to a part, and that don't run yet.
fn missing(text: &str, part: Option<&Part>) -> String {
    let speaks = |name: &str| text.contains(&format!("`{name}`"));
    let belongs = |name: &str| {
        let of = words::of(name).map(|(of, _)| of.name);
        part.is_some_and(|part| of == Some(part.name))
    };
    let missing: Vec<String> = FUNCTIONS
        .iter()
        .map(|function| function.name)
        .filter(|name| !RUNS.contains(name) && (speaks(name) || belongs(name)))
        .map(|name| format!("`{name}`"))
        .collect();
    match missing.as_slice() {
        [] => String::new(),
        missing => format!(
            "\n## Not there yet\n\n{}. Blank can't do this yet. When a job needs it, say so, \
             and don't build a way around it.\n",
            missing.join(", ")
        ),
    }
}

/// The first page.
pub(super) fn start() -> String {
    let (kept, left): (Vec<&str>, Vec<&str>) = words::START
        .lines()
        .partition(|line| !of_a_missing_part(line));
    let text = kept.join("\n") + "\n";
    let parts: Vec<&str> = left
        .iter()
        .filter_map(|line| line.split('`').nth(1))
        .collect();
    let note = match parts.as_slice() {
        [] => String::new(),
        parts => format!("\nNothing runs yet in these parts: {}.\n", parts.join(", ")),
    };
    let missing = missing(&text, None);
    format!("{text}{missing}{note}")
}

/// One part, for the person the database is opened as, with only the functions that reach one
/// customer when the AI reads `one_chat`. The error says what to open instead.
pub(super) async fn part(
    db: &Database,
    name: &str,
    one_chat: bool,
) -> Result<String, (String, String)> {
    let Some(part) = PARTS.iter().find(|part| part.name == name) else {
        let named: Vec<&str> = PARTS
            .iter()
            .filter(|part| running(part).next().is_some())
            .map(|part| part.name)
            .collect();
        let why = format!("There is no part named {name}.");
        return Err((why, format!("one of: {}", named.join(", "))));
    };
    let open = running(part).filter(|function| !one_chat || reaches_one(function));
    let functions: Vec<String> = open.map(words::describe).collect();
    if functions.is_empty() && one_chat {
        let why = format!("Nothing in {name} is open while you read a chat.");
        return Err((why, "chats".to_string()));
    }
    if functions.is_empty() {
        let why = format!("Nothing runs yet in {name}.");
        return Err((
            why,
            "tell the person that Blank can't do this yet".to_string(),
        ));
    }
    let now = serde_json::to_string_pretty(&now(db, part).await).unwrap_or_default();
    let tables = match db.whatsapp_tables(part.tables).await {
        Ok(tables) => tables.unwrap_or_default(),
        Err(error) => {
            tracing::warn!(reason = %format!("{error:#}"), "WhatsApp's tables could not be read");
            String::new()
        }
    };
    Ok(format!(
        "## Now\n{now}\n\n{}\n## Tables\n\n{tables}\n\n## Functions\n\n{}{}",
        part.guide,
        functions.join("\n"),
        missing(part.guide, Some(part)),
    ))
}

/// How things stand now, as far as the person may see it.
async fn now(db: &Database, part: &Part) -> Value {
    let mut now = Map::new();
    for (what, sql) in NUMBERS.iter().chain(more(part.name)) {
        let Ok(ReadOutcome::Rows(read)) = db.read_rows(*sql, MOST_LINES, None).await else {
            continue;
        };
        let line = |row: &String| {
            let row: Value = serde_json::from_str(row).ok()?;
            Some(row["line"].clone())
        };
        let mut lines: Vec<Value> = read.rows.iter().filter_map(line).collect();
        if read.more {
            lines.push(json!("and more: read the table"));
        }
        now.insert(what.to_string(), Value::Array(lines));
    }
    Value::Object(now)
}
