//! What Meta allows in a flow. Its parts, their names and their limits are Meta's own.

use crate::{
    Flow, FlowPart, FlowPartKind, Refusal,
    rules::text::{ASKS_FOR_NUMBERS, asks_for_numbers, repeated, too_long},
};

pub const LONGEST_NAME: usize = 200;
pub const LONGEST_TITLE: usize = 30;
pub const LONGEST_BUTTON: usize = 35;
/// On the button of the message that opens the flow.
pub const LONGEST_LABEL: usize = 25;
pub const LONGEST_OPTION: usize = 30;
pub const LONGEST_HELPER: usize = 80;
pub const MOST_PARTS: usize = 50;
/// Of photos or documents in one answer.
pub const MOST_FILES: u32 = 10;

/// What one kind of part has and how much fits into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartRule {
    /// The most characters of the question or the text. A picture has none.
    pub longest: Option<usize>,
    /// The most options.
    pub options: Option<usize>,
    /// The most of this kind on one screen. Photos and documents count together.
    pub on_a_screen: Option<usize>,
    /// Somebody answers it.
    pub asks: bool,
    /// It can have a line that helps.
    pub helper: bool,
}

impl FlowPartKind {
    pub fn rule(self) -> PartRule {
        use FlowPartKind::*;
        let (longest, options, on_a_screen) = match self {
            LargeHeading | SmallHeading => (Some(80), None, None),
            Body => (Some(4096), None, None),
            Caption => (Some(409), None, None),
            Image => (None, None, Some(3)),
            ShortAnswer | Paragraph => (Some(20), None, None),
            DatePicker | Calendar => (Some(40), None, None),
            SingleChoice | MultipleChoice => (Some(30), Some(20), None),
            Dropdown => (Some(20), Some(200), None),
            OptIn => (Some(120), None, Some(5)),
            Photos | Documents => (Some(80), None, Some(1)),
        };
        let helper = matches!(self, ShortAnswer | Paragraph | DatePicker | Calendar);
        PartRule {
            longest,
            options,
            on_a_screen,
            asks: !matches!(self, LargeHeading | SmallHeading | Body | Caption | Image),
            helper,
        }
    }

    /// Whether the two count together towards what one screen can have.
    fn counts_with(self, other: FlowPartKind) -> bool {
        let uploads = [FlowPartKind::Photos, FlowPartKind::Documents];
        self == other || uploads.contains(&self) && uploads.contains(&other)
    }
}

/// Everything wrong with a flow before it is published. Whoever asks knows whether another flow
/// has its name.
pub fn check(flow: &Flow, name_taken: bool) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    let name = flow.name.trim();
    if name.is_empty() {
        wrong.push(Refusal::empty("name", "Enter a flow name."));
    } else if name_taken {
        wrong.push(Refusal::at("name", format!("{name} already exists.")));
    }
    wrong.extend(too_long("name", name, LONGEST_NAME));
    wrong.extend(too_long("label", &flow.label, LONGEST_LABEL));
    if flow.screens.is_empty() {
        wrong.push(
            Refusal::empty("screens", "Add content to this screen.")
                .next("content, or leave the screen out"),
        );
    }
    let mut files = 0;
    for (place, screen) in flow.screens.iter().enumerate() {
        let at = |field: &str| format!("screens.{place}.{field}");
        if screen.title.trim().is_empty() {
            wrong.push(Refusal::empty(at("title"), "Enter a screen title."));
        }
        wrong.extend(too_long(&at("title"), &screen.title, LONGEST_TITLE));
        if screen.button.trim().is_empty() {
            wrong.push(Refusal::empty(at("button"), "Enter the button text."));
        }
        wrong.extend(too_long(&at("button"), &screen.button, LONGEST_BUTTON));
        if screen.parts.is_empty() {
            wrong.push(
                Refusal::empty(at("parts"), "Add content to this screen.")
                    .next("content, or leave the screen out"),
            );
        }
        if screen.parts.len() > MOST_PARTS {
            wrong.push(Refusal::at(at("parts"), on_a_screen(MOST_PARTS)));
        }
        for (part, what) in screen.parts.iter().enumerate() {
            let at = format!("screens.{place}.parts.{part}");
            let before = &screen.parts[..part];
            let same = before
                .iter()
                .filter(|other| what.kind.counts_with(other.kind));
            if let Some(most) = what.kind.rule().on_a_screen
                && same.count() >= most
            {
                wrong.push(Refusal::at(format!("{at}.kind"), on_a_screen(most)));
            }
            let fitted = files <= MOST_FILES;
            files = what.up_to.unwrap_or_default().saturating_add(files);
            if fitted && files > MOST_FILES {
                let why = format!("One form can take up to {MOST_FILES} files.");
                wrong.push(Refusal::at(format!("{at}.up_to"), why).next("fewer files"));
            }
            check_part(&at, what, &mut wrong);
        }
    }
    wrong
}

fn on_a_screen(most: usize) -> String {
    format!("{most} on a screen")
}

fn check_part(at: &str, part: &FlowPart, wrong: &mut Vec<Refusal>) {
    let rule = part.kind.rule();
    let ask = format!("{at}.ask");
    if part.ask.trim().is_empty() {
        let why = match rule.longest {
            None => "Choose a JPG or PNG.",
            Some(_) if rule.asks => "Enter a label.",
            Some(_) => "Enter the text.",
        };
        wrong.push(Refusal::empty(&ask, why));
    }
    if let Some(longest) = rule.longest {
        wrong.extend(too_long(&ask, &part.ask, longest));
        if asks_for_numbers(&part.ask) || part.options.iter().any(|text| asks_for_numbers(text)) {
            wrong.push(
                Refusal::at(&ask, ASKS_FOR_NUMBERS)
                    .next("leave the question out")
                    .warning(),
            );
        }
    }
    if let Some(most) = rule.options {
        let at = format!("{at}.options");
        let options = || part.options.iter().map(String::as_str);
        if part.options.is_empty() || options().any(|option| option.trim().is_empty()) {
            wrong.push(Refusal::empty(&at, "Fill in every option."));
        } else if !repeated(options()).is_empty() {
            wrong.push(
                Refusal::at(&at, "Two options can't have the same text.").next("different options"),
            );
        }
        if part.options.len() > most {
            let why = format!("{} of {most} options", part.options.len());
            wrong.push(Refusal::at(&at, why));
        }
        wrong.extend(options().find_map(|option| too_long(&at, option, LONGEST_OPTION)));
    }
    wrong.extend(too_long(
        &format!("{at}.helper"),
        &part.helper,
        LONGEST_HELPER,
    ));
}
