//! Adding something to a screen: the kinds of parts there are, and what a new one has.

use blank_ui::{Button, icons, sizes::CONTROL_HEIGHT};
use blank_whatsapp::{AnswerKind, FlowPart, FlowPartKind, rules::flow::MOST_PARTS};
use gpui::{Context, Div, Window, div, prelude::*, px};

use super::{FlowForm, words::of_part};
use crate::whatsapp::parts::{MenuChoice, MenuLine};

/// The kinds in the groups they are offered in.
const KINDS: [(&str, &[FlowPartKind]); 5] = {
    use FlowPartKind::*;
    [
        ("Text", &[LargeHeading, SmallHeading, Body, Caption]),
        ("Media", &[Image]),
        (
            "Text answer",
            &[ShortAnswer, Paragraph, DatePicker, Calendar],
        ),
        (
            "Selection",
            &[SingleChoice, MultipleChoice, Dropdown, OptIn],
        ),
        ("Upload", &[Photos, Documents]),
    ]
};
/// How many photos or documents a new question takes.
const FILES: u32 = 3;

/// What a kind is called.
pub fn kind_name(kind: FlowPartKind) -> &'static str {
    match kind {
        FlowPartKind::LargeHeading => "Large heading",
        FlowPartKind::SmallHeading => "Small heading",
        FlowPartKind::Body => "Body",
        FlowPartKind::Caption => "Caption",
        FlowPartKind::Image => "Image",
        FlowPartKind::ShortAnswer => "Short answer",
        FlowPartKind::Paragraph => "Paragraph",
        FlowPartKind::DatePicker => "Date picker",
        FlowPartKind::Calendar => "Calendar",
        FlowPartKind::SingleChoice => "Single choice",
        FlowPartKind::MultipleChoice => "Multiple choice",
        FlowPartKind::Dropdown => "Dropdown",
        FlowPartKind::OptIn => "Opt-in",
        FlowPartKind::Photos => "Photos",
        FlowPartKind::Documents => "Documents",
    }
}

/// Whether somebody answers it with files.
pub fn takes_files(kind: FlowPartKind) -> bool {
    matches!(kind, FlowPartKind::Photos | FlowPartKind::Documents)
}

/// A new part of this kind, with nothing in it yet.
fn new_part(kind: FlowPartKind) -> FlowPart {
    let rule = kind.rule();
    FlowPart {
        kind,
        ask: String::new(),
        options: rule.options.map(|_| String::new()).into_iter().collect(),
        helper: String::new(),
        must: rule.asks && kind != FlowPartKind::OptIn,
        column: None,
        takes: AnswerKind::Text,
        up_to: takes_files(kind).then_some(FILES),
    }
}

impl FlowForm {
    /// The button that adds a part, with the kinds in a menu.
    pub(super) fn add_button(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let take = |this: &mut Self, key: &str, _: &mut Window, cx: &mut Context<Self>| {
            let mut kinds = KINDS.iter().flat_map(|(_, kinds)| kinds.iter());
            if let Some(kind) = kinds.find(|kind| kind_name(**kind) == key) {
                this.add_part(*kind, cx);
            }
        };
        let menu = self.menu("add", CONTROL_HEIGHT, take, window, cx);
        let open = menu.clone();
        let add = Button::new("add-content", "Add content")
            .plain()
            .icon(icons::PLUS)
            .disabled(self.part_count() >= MOST_PARTS)
            .on_click(cx.listener(move |this, click, window, cx| {
                let lines = this.kinds_offered();
                open.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
            }));
        div().relative().mt(px(2.0)).child(add).child(menu)
    }

    fn kinds_offered(&self) -> Vec<MenuLine> {
        let screen = self.flow.screens.get(self.screen);
        let choice = |kind: FlowPartKind| -> MenuLine {
            let choice = MenuChoice::new(kind_name(kind), kind_name(kind));
            let Some(most) = kind.rule().on_a_screen else {
                return choice.into();
            };
            let parts = screen.iter().flat_map(|screen| &screen.parts);
            let same = parts
                .filter(|part| part.kind == kind || takes_files(part.kind) && takes_files(kind));
            let full = same.count() >= most;
            let choice = choice.more(format!("{most} on a screen"));
            choice.disabled(full).into()
        };
        KINDS
            .iter()
            .flat_map(|(group, kinds)| {
                let heading = MenuLine::Heading((*group).into());
                std::iter::once(heading).chain(kinds.iter().map(|kind| choice(*kind)))
            })
            .collect()
    }

    /// Adds a part after the others, open for writing.
    fn add_part(&mut self, kind: FlowPartKind, cx: &mut Context<Self>) {
        let Some(screen) = self.flow.screens.get_mut(self.screen) else {
            return;
        };
        screen.parts.push(new_part(kind));
        let place = screen.parts.len() - 1;
        self.part = Some(place);
        self.changed(cx);
        self.go_to(of_part(self.screen, place, "ask"), cx);
    }
}
