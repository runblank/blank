//! What people fill in, in the words of the flow.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Answered, FlowAnswer, FlowPartKind};

/// One question of a flow that is out, kept under the name its answer comes back under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub ask: String,
    pub kind: FlowPartKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    /// The id of the list that the answer goes to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
    /// Which question it is, counted from the first.
    #[serde(default)]
    pub place: u32,
    /// The words of the options that come back as something else.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
}

impl Asked {
    fn read(&self, answer: Answered) -> Option<Answered> {
        let words = |chosen: String| self.options.get(&chosen).cloned().unwrap_or(chosen);
        Some(match answer {
            Answered::Text(text) if text.trim().is_empty() => return None,
            Answered::Choices(chosen) if chosen.is_empty() => return None,
            Answered::Files(files) if files.is_empty() => return None,
            Answered::Text(text) => match self.kind {
                FlowPartKind::DatePicker | FlowPartKind::Calendar if is_day(&text) => {
                    Answered::Day(text)
                }
                FlowPartKind::SingleChoice
                | FlowPartKind::Dropdown
                | FlowPartKind::MultipleChoice => Answered::Choices(vec![words(text)]),
                _ => Answered::Text(text),
            },
            Answered::Choices(chosen) => Answered::Choices(chosen.into_iter().map(words).collect()),
            other => other,
        })
    }
}

/// Puts the answers as Meta gives them into the words of the flow and the order of its
/// questions. One that Blank doesn't know keeps Meta's name and comes last. What wasn't
/// answered is left out.
pub fn in_words(asked: &BTreeMap<String, Asked>, given: Vec<FlowAnswer>) -> Vec<FlowAnswer> {
    let mut answers: Vec<(u32, FlowAnswer)> = Vec::new();
    for answer in given {
        let Some(asked) = asked.get(&answer.ask) else {
            answers.push((u32::MAX, answer));
            continue;
        };
        if let Some(given) = asked.read(answer.answer) {
            let answer = FlowAnswer {
                ask: asked.ask.clone(),
                column: asked.column.clone(),
                answer: given,
            };
            answers.push((asked.place, answer));
        }
    }
    answers.sort_by_key(|(place, _)| *place);
    answers.into_iter().map(|(_, answer)| answer).collect()
}

fn is_day(text: &str) -> bool {
    text.parse::<jiff::civil::Date>().is_ok()
}
