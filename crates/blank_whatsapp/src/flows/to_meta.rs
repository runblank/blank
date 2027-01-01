//! A flow as Meta keeps it: its own JSON, with a name for every question, and where in the form
//! something stands that Meta finds wrong.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Map, Value, json};

use super::Asked;
use crate::{AnswerKind, Flow, FlowPart, FlowPartKind, Refusal, rules::flow::MOST_FILES};

/// The version of Meta's JSON that Blank writes.
pub(super) const VERSION: &str = "7.3";

/// How much of a question stands in its name. The rest of the name tells it from all others.
const LONGEST_SLUG: usize = 40;

impl FlowPartKind {
    /// What Meta calls a part of this kind.
    pub(super) fn at_meta(self) -> &'static str {
        match self {
            FlowPartKind::LargeHeading => "TextHeading",
            FlowPartKind::SmallHeading => "TextSubheading",
            FlowPartKind::Body => "TextBody",
            FlowPartKind::Caption => "TextCaption",
            FlowPartKind::Image => "Image",
            FlowPartKind::ShortAnswer => "TextInput",
            FlowPartKind::Paragraph => "TextArea",
            FlowPartKind::DatePicker => "DatePicker",
            FlowPartKind::Calendar => "CalendarPicker",
            FlowPartKind::SingleChoice => "RadioButtonsGroup",
            FlowPartKind::MultipleChoice => "CheckboxGroup",
            FlowPartKind::Dropdown => "Dropdown",
            FlowPartKind::OptIn => "OptIn",
            FlowPartKind::Photos => "PhotoPicker",
            FlowPartKind::Documents => "DocumentPicker",
        }
    }
}

impl AnswerKind {
    pub(super) fn at_meta(self) -> &'static str {
        match self {
            AnswerKind::Text => "text",
            AnswerKind::Number => "number",
            AnswerKind::Email => "email",
            AnswerKind::Phone => "phone",
            AnswerKind::Password => "password",
            AnswerKind::Passcode => "passcode",
        }
    }
}

impl Flow {
    /// The whole flow in Meta's JSON. The pictures are given by their paths, written in
    /// base64. Nothing when one is missing.
    pub fn for_meta(&self, pictures: &HashMap<String, String>) -> Option<Value> {
        let names = self.names();
        let mut files = self.files_shared_out().into_iter();
        let last = self.screens.len().checked_sub(1)?;
        let mut screens = Vec::new();
        for (place, screen) in self.screens.iter().enumerate() {
            let mut parts = Vec::new();
            for (part, name) in screen.parts.iter().zip(&names[place]) {
                parts.push(match part.kind {
                    FlowPartKind::Image => json!({
                        "type": part.kind.at_meta(),
                        "src": pictures.get(&part.ask)?,
                        "scale-type": "contain",
                    }),
                    _ if part.kind.rule().asks => question(part, name, &mut files),
                    _ => json!({ "type": part.kind.at_meta(), "text": part.ask }),
                });
            }
            let goes_on = match place == last {
                true => json!({ "name": "complete", "payload": everything(&names) }),
                false => json!({
                    "name": "navigate",
                    "next": { "type": "screen", "name": screen_id(place + 1) },
                    "payload": {},
                }),
            };
            parts.push(json!({
                "type": "Footer",
                "label": screen.button,
                "on-click-action": goes_on,
            }));
            let mut whole = json!({
                "id": screen_id(place),
                "title": screen.title,
                "data": {},
                "layout": { "type": "SingleColumnLayout", "children": parts },
            });
            if place == last {
                whole["terminal"] = true.into();
                whole["success"] = true.into();
            }
            screens.push(whole);
        }
        Some(json!({ "version": VERSION, "screens": screens }))
    }

    /// Everything that is asked, by the name its answer comes back under.
    pub fn asked(&self) -> BTreeMap<String, Asked> {
        let names = self.names().into_iter().flatten();
        let parts = self.screens.iter().flat_map(|screen| &screen.parts);
        let asked = names.zip(parts).filter(|(_, part)| part.kind.rule().asks);
        let asked = asked.enumerate().map(|(place, (name, part))| {
            let asked = Asked {
                ask: part.ask.trim().to_string(),
                kind: part.kind,
                column: part.column.clone(),
                list: None,
                place: u32::try_from(place).unwrap_or(u32::MAX),
                options: BTreeMap::new(),
            };
            (name, asked)
        });
        asked.collect()
    }

    /// The names of the parts of each screen. A question keeps its name as long as it asks the
    /// same, wherever it stands. So an answer that comes late is still understood.
    fn names(&self) -> Vec<Vec<String>> {
        let mut used: HashMap<String, u32> = HashMap::new();
        let mut name = |part: &FlowPart| {
            let name = name_of(part);
            if name.is_empty() {
                return name;
            }
            let times = used.entry(name.clone()).or_default();
            *times += 1;
            match *times {
                1 => name,
                times => format!("{name}_{times}"),
            }
        };
        let screens = self.screens.iter();
        screens
            .map(|screen| screen.parts.iter().map(&mut name).collect())
            .collect()
    }

    /// How many files each part that asks for some can take, in order. Meta takes only so many
    /// in all.
    fn files_shared_out(&self) -> Vec<u32> {
        let wanted: Vec<u32> = self.questions().filter_map(|part| part.up_to).collect();
        let (mut left, mut after) = (MOST_FILES, wanted.len() as u32);
        let share = wanted.into_iter().map(|wanted| {
            after -= 1;
            let share = wanted.clamp(1, left.saturating_sub(after).max(1));
            left = left.saturating_sub(share);
            share
        });
        share.collect()
    }
}

fn question(part: &FlowPart, name: &str, files: &mut impl Iterator<Item = u32>) -> Value {
    let mut whole = json!({
        "type": part.kind.at_meta(),
        "name": name,
        "label": part.ask,
    });
    let mut set = |key: &str, value: Value| whole[key] = value;
    if !part.helper.trim().is_empty() && part.kind.rule().helper {
        set("helper-text", part.helper.as_str().into());
    }
    if let Some((least, most)) = files_of(part.kind) {
        set(least, u32::from(part.must).into());
        set(most, files.next().unwrap_or(1).into());
        return whole;
    }
    set("required", part.must.into());
    if part.kind.rule().options.is_some() {
        let options = part.options.iter();
        let options = options.map(|option| json!({ "id": option, "title": option }));
        set("data-source", options.collect());
    }
    match part.kind {
        FlowPartKind::ShortAnswer => set("input-type", part.takes.at_meta().into()),
        FlowPartKind::Calendar => set("mode", "single".into()),
        _ => {}
    }
    whole
}

/// How Meta calls the fewest and the most files of a part that asks for some.
pub(super) fn files_of(kind: FlowPartKind) -> Option<(&'static str, &'static str)> {
    match kind {
        FlowPartKind::Photos => Some(("min-uploaded-photos", "max-uploaded-photos")),
        FlowPartKind::Documents => Some(("min-uploaded-documents", "max-uploaded-documents")),
        _ => None,
    }
}

/// What the last screen sends: the answers of every screen.
fn everything(names: &[Vec<String>]) -> Value {
    let last = names.len() - 1;
    let mut whole = Map::new();
    for (place, names) in names.iter().enumerate() {
        for name in names.iter().filter(|name| !name.is_empty()) {
            let answer = match place == last {
                true => format!("${{form.{name}}}"),
                false => format!("${{screen.{}.form.{name}}}", screen_id(place)),
            };
            whole.insert(name.clone(), answer.into());
        }
    }
    whole.into()
}

/// Meta allows only letters in it: A to Z, then AA and on.
fn screen_id(place: usize) -> String {
    let (mut letters, mut left) = (String::new(), place + 1);
    while left > 0 {
        left -= 1;
        letters.insert(0, char::from(b'A' + (left % 26) as u8));
        left /= 26;
    }
    format!("SCREEN_{letters}")
}

/// The name of a question: its words as far as Meta can read them, and a number made of all of
/// them and of its kind. Empty for what nobody answers.
fn name_of(part: &FlowPart) -> String {
    if !part.kind.rule().asks {
        return String::new();
    }
    let ask = part.ask.trim();
    let mut slug = String::new();
    for letter in ask.chars().take(LONGEST_SLUG) {
        if letter.is_ascii_alphanumeric() {
            slug.push(letter.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('_') {
            slug.push('_');
        }
    }
    let whole = part.kind.at_meta().bytes().chain([0]).chain(ask.bytes());
    // FNV-1a, which gives the same on every computer.
    let number = whole.fold(0x811c_9dc5_u32, |number, byte| {
        (number ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    format!("{}_{number:08x}", slug.trim_end_matches('_'))
        .trim_start_matches('_')
        .to_string()
}

/// What Meta finds wrong in a flow, each at the part of the form it is about, in Meta's words.
pub fn flow_mistakes(flow: &Flow, said: &Value) -> Vec<Refusal> {
    let all = said["validation_errors"].as_array();
    let all = all.into_iter().flatten().filter_map(|wrong| {
        let why = wrong["message"].as_str()?;
        let paths = wrong["pointers"].as_array();
        let path = paths.and_then(|all| all.first()?["path"].as_str());
        let path = path.or(wrong["path"].as_str()).unwrap_or_default();
        Some(match place_in(flow, path) {
            Some(at) => Refusal::at(at, why),
            None => Refusal::new(why),
        })
    });
    all.collect()
}

/// Where in the form stands what Meta calls `screens[0].layout.children[1].label`.
fn place_in(flow: &Flow, path: &str) -> Option<String> {
    let number = |part: &str| -> Option<usize> {
        let (_, after) = path.split_once(part)?;
        after.split(']').next()?.parse().ok()
    };
    let screen = number("screens[")?;
    let parts = &flow.screens.get(screen)?.parts;
    let at = format!("screens.{screen}");
    let Some(part) = number("children[") else {
        let field = if path.ends_with("title") {
            "title"
        } else {
            "parts"
        };
        return Some(format!("{at}.{field}"));
    };
    // The button comes after all others.
    if part >= parts.len() {
        return Some(format!("{at}.button"));
    }
    let field = if path.contains("data-source") {
        "options"
    } else if path.ends_with("helper-text") {
        "helper"
    } else {
        "ask"
    };
    Some(format!("{at}.parts.{part}.{field}"))
}
