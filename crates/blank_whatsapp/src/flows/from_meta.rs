//! A flow as Meta gives it back. One that was made elsewhere can have more in it than Blank
//! knows.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::{Asked, to_meta::files_of};
use crate::{AnswerKind, FlowPart, FlowPartKind, FlowScreen};

/// What is in a flow.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlowInside {
    /// Its screens, as far as Blank knows their parts. The `ask` of a picture is the picture
    /// itself in base64.
    pub screens: Vec<FlowScreen>,
    /// What it asks, by the names the answers come back under.
    pub asked: BTreeMap<String, Asked>,
    /// There is more in it than Blank knows.
    pub more: bool,
}

/// What Blank knows of a part beside what makes it up, with the values it can have. A value
/// that is missing is the usual one.
const USUAL: [(&str, &[&str]); 6] = [
    ("visible", &["true"]),
    ("enabled", &["true"]),
    ("mode", &["\"single\""]),
    ("scale-type", &["\"contain\""]),
    ("init-value", &["\"\"", "false", "[]"]),
    ("description", &["\"\""]),
];

impl FlowInside {
    pub fn read(json: &Value) -> Option<FlowInside> {
        let mut inside = FlowInside {
            more: has_more(json.as_object()?, &["version", "screens"]),
            ..FlowInside::default()
        };
        let screens = json["screens"].as_array()?;
        for (place, screen) in screens.iter().enumerate() {
            let next = screens.get(place + 1).map(|next| &next["id"]);
            inside.screen(screen, next)?;
        }
        Some(inside)
    }

    fn screen(&mut self, said: &Value, next: Option<&Value>) -> Option<()> {
        let known = ["id", "title", "terminal", "success", "data", "layout"];
        self.more |= has_more(said.as_object()?, &known);
        self.more |= said["data"]
            .as_object()
            .is_some_and(|data| !data.is_empty());
        let mut screen = FlowScreen {
            title: text(&said["title"]),
            ..FlowScreen::default()
        };
        let mut children: Vec<&Value> = Vec::new();
        for child in said["layout"]["children"].as_array()? {
            match child["type"] == "Form" {
                true => {
                    self.more |= has_more(child.as_object()?, &["type", "name", "children"]);
                    children.extend(child["children"].as_array()?);
                }
                false => children.push(child),
            }
        }
        let mut button = None;
        for child in children {
            if child["type"] == "Footer" {
                self.more |= has_more(child.as_object()?, &["type", "label", "on-click-action"]);
                button = Some(child);
                continue;
            }
            match self.part(child) {
                Some(part) => screen.parts.push(part),
                None => self.more = true,
            }
        }
        match button {
            Some(button) => {
                screen.button = text(&button["label"]);
                let does = &button["on-click-action"];
                self.more |= match next {
                    Some(next) => does["name"] != "navigate" || does["next"]["name"] != *next,
                    None => does["name"] != "complete",
                };
            }
            None => self.more = true,
        }
        self.screens.push(screen);
        Some(())
    }

    fn part(&mut self, said: &Value) -> Option<FlowPart> {
        use FlowPartKind::*;
        let kinds = [
            LargeHeading,
            SmallHeading,
            Body,
            Caption,
            Image,
            ShortAnswer,
            Paragraph,
            DatePicker,
            Calendar,
            SingleChoice,
            MultipleChoice,
            Dropdown,
            OptIn,
            Photos,
            Documents,
        ];
        let kind = kinds
            .into_iter()
            .find(|kind| said["type"] == kind.at_meta())?;
        let rule = kind.rule();
        let mut part = FlowPart {
            kind,
            ask: text(match kind {
                Image => &said["src"],
                _ if rule.asks => &said["label"],
                _ => &said["text"],
            }),
            options: Vec::new(),
            helper: text(&said["helper-text"]),
            must: said["required"] == true,
            column: None,
            takes: AnswerKind::Text,
            up_to: None,
        };
        let mut known = vec!["type"];
        known.extend(match kind {
            Image => vec!["src"],
            _ if rule.asks => vec!["label", "name"],
            _ => vec!["text"],
        });
        if let Some((least, most)) = files_of(kind) {
            known.extend([least, most]);
            let fewest = said[least].as_u64().unwrap_or(0);
            part.must = fewest > 0;
            self.more |= fewest > 1;
            part.up_to = said[most]
                .as_u64()
                .and_then(|most| u32::try_from(most).ok());
        } else if rule.asks {
            known.push("required");
        }
        if rule.helper {
            known.push("helper-text");
        }
        if kind == ShortAnswer {
            known.push("input-type");
            let takes = said["input-type"].as_str().unwrap_or("text");
            part.takes = takes_named(takes)?;
        }
        let mut options = BTreeMap::new();
        if rule.options.is_some() {
            known.push("data-source");
            for option in said["data-source"].as_array().into_iter().flatten() {
                self.more |= has_more(option.as_object()?, &["id", "title"]);
                let (id, title) = (text(&option["id"]), text(&option["title"]));
                part.options.push(title.clone());
                if id != title {
                    options.insert(id, title);
                }
            }
            // They come out of something else, such as a screen before.
            self.more |= part.options.is_empty();
        }
        self.more |= has_more(said.as_object()?, &known) || part.ask.contains("${");
        if rule.asks {
            let asked = Asked {
                ask: part.ask.clone(),
                kind,
                column: None,
                list: None,
                place: u32::try_from(self.asked.len()).unwrap_or(u32::MAX),
                options,
            };
            self.asked.insert(text(&said["name"]), asked);
        }
        Some(part)
    }

    /// Takes the columns of the same questions of an older version of the flow, or of the one
    /// that was made in Blank.
    pub fn keep_columns(&mut self, before: &[FlowScreen]) {
        let before = before.iter().flat_map(|screen| &screen.parts);
        let before: Vec<&FlowPart> = before.filter(|part| part.column.is_some()).collect();
        let mut used = BTreeSet::new();
        for part in self.screens.iter_mut().flat_map(|screen| &mut screen.parts) {
            let same = before.iter().enumerate().find(|(place, other)| {
                other.kind == part.kind && other.ask == part.ask && !used.contains(place)
            });
            if let Some((place, same)) = same {
                used.insert(place);
                part.column.clone_from(&same.column);
            }
        }
        let parts = self.screens.iter().flat_map(|screen| &screen.parts);
        let parts: Vec<&FlowPart> = parts.filter(|part| part.kind.rule().asks).collect();
        for asked in self.asked.values_mut() {
            let part = parts.get(asked.place as usize);
            asked.column = part.and_then(|part| part.column.clone());
        }
    }
}

fn takes_named(name: &str) -> Option<AnswerKind> {
    let all = [
        AnswerKind::Text,
        AnswerKind::Number,
        AnswerKind::Email,
        AnswerKind::Phone,
        AnswerKind::Password,
        AnswerKind::Passcode,
    ];
    all.into_iter().find(|takes| takes.at_meta() == name)
}

fn text(said: &Value) -> String {
    said.as_str().unwrap_or_default().to_string()
}

/// Whether there is something beside what Blank knows, other than what is usual anyway.
fn has_more(said: &Map<String, Value>, known: &[&str]) -> bool {
    said.iter().any(|(key, value)| {
        let usual = USUAL.iter().find(|(usual, _)| usual == key);
        let usual = usual.is_some_and(|(_, values)| values.contains(&&*value.to_string()));
        !known.contains(&key.as_str()) && !usual
    })
}
