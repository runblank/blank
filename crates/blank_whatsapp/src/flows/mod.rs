//! Flows and Meta: what a flow has before anybody says it, how it is written for Meta and read
//! again, and what people fill in.

mod answers;
mod from_meta;
mod news;
#[cfg(test)]
mod tests;
mod to_meta;

pub use answers::{Asked, in_words};
pub use from_meta::FlowInside;
pub use news::{FLOW_FIELD, FlowAtMeta, FlowNews, FlowSaid, FlowStands};
pub use to_meta::flow_mistakes;

use crate::{Flow, FlowPart, FlowPartKind, rules::flow};

/// What a draft is called that nobody gave a name.
pub const NO_NAME: &str = "No name";

/// What the message says that opens a flow when nobody wrote anything.
const TEXT: &str = "Please fill in this form.";

/// The buttons of a screen that has others after it, and of the last one.
const GOES_ON: &str = "Continue";
const SENDS: &str = "Send";

/// How many photos or documents they can add when nobody said it.
const FILES: u32 = 3;

impl Flow {
    /// Everything that is asked, in order.
    pub fn questions(&self) -> impl Iterator<Item = &FlowPart> {
        let parts = self.screens.iter().flat_map(|screen| &screen.parts);
        parts.filter(|part| part.kind.rule().asks)
    }

    /// Fills in what the message and the last choices of a part need, where nothing was said.
    pub fn settle(&mut self) {
        if self.text.trim().is_empty() {
            self.text = TEXT.to_string();
        }
        if self.label.trim().is_empty() {
            self.label = self.name.chars().take(flow::LONGEST_LABEL).collect();
        }
        for part in self.screens.iter_mut().flat_map(|screen| &mut screen.parts) {
            let rule = part.kind.rule();
            if self.answers_go_to.is_none() || !rule.asks {
                part.column = None;
            }
            part.up_to = matches!(part.kind, FlowPartKind::Photos | FlowPartKind::Documents)
                .then(|| part.up_to.unwrap_or(FILES).clamp(1, flow::MOST_FILES));
        }
    }

    /// Names the buttons of the screens that have none. A form shows them empty instead.
    pub fn name_buttons(&mut self) {
        let last = self.screens.len().saturating_sub(1);
        for (place, screen) in self.screens.iter_mut().enumerate() {
            if screen.button.trim().is_empty() {
                screen.button = if place == last { SENDS } else { GOES_ON }.to_string();
            }
        }
    }
}
