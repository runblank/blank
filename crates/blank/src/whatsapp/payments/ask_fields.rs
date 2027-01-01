//! The fields of the window that asks for a payment.

use blank_ui::{PickChoice, PickList, PickListEvent, PickListSize};
use blank_whatsapp::{
    PayButton,
    rules::{
        message::{LONGEST_BODY, LONGEST_FOOTER},
        selling::LONGEST_ORDER,
    },
};
use gpui::{AnyElement, Context, Div, Entity, Subscription, Window, div, prelude::*, px};

use super::{
    ask::AskForPayment,
    asked::{Asked, PAY_WITHIN},
};
use crate::whatsapp::{
    parts::{FormArea, FormCell, FormText},
    write::fields::{MESSAGE_HEIGHT, Shape},
};

/// The field with the message.
pub(super) const TEXT: &str = "text";

/// The room between two cells.
const GAP: f32 = 16.0;

/// What the button of the message can say, in WhatsApp's own words.
const BUTTONS: [(PayButton, &str); 2] = [
    (PayButton::ReviewAndPay, "Review and Pay"),
    (PayButton::PayNow, "Pay Now"),
];

/// How a field of one line is made.
#[derive(Clone, Copy)]
enum Look {
    /// Counts its characters against the most it holds.
    Counted(usize),
}

impl Look {
    fn make(self, window: &mut Window, cx: &mut Context<FormText>) -> FormText {
        match self {
            Self::Counted(max) => FormText::counted(max, window, cx).in_dialog(),
        }
    }
}

/// The fields with a few choices.
pub(super) struct Picks {
    within: Entity<PickList>,
    button: Entity<PickList>,
    _heard: [Subscription; 2],
}

fn same(words: &'static str) -> PickChoice {
    PickChoice::new(words, words)
}

impl AskForPayment {
    pub(super) fn make_picks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut list = |choices: &[&'static str], chosen: String, cx: &mut Context<Self>| {
            let choices = choices.iter().map(|words| same(words)).collect();
            cx.new(|cx| {
                PickList::new(window, cx)
                    .with_no_none()
                    .with_placeholder("None")
                    .with_choices(choices)
                    .with_chosen(chosen)
                    .with_size(PickListSize::Tall)
            })
        };
        let buttons = BUTTONS.map(|(_, words)| words);
        let chosen = BUTTONS.iter().find(|(it, _)| *it == self.asked.button);
        let button = chosen.map_or("", |(_, words)| words).to_string();
        let button = list(&buttons, button, cx);
        let within = list(&PAY_WITHIN, self.asked.pay_within.clone(), cx);
        let heard = [
            cx.subscribe(&within, |this, _, event, cx| {
                this.picked(event, cx, |asked, words| asked.pay_within = words);
            }),
            cx.subscribe(&button, |this, _, event, cx| {
                this.picked(event, cx, |asked, words| {
                    let taken = BUTTONS.iter().find(|(_, it)| *it == words);
                    asked.button = taken.map(|(button, _)| *button).unwrap_or_default();
                });
            }),
        ];
        self.picks = Some(Picks {
            within,
            button,
            _heard: heard,
        });
    }

    fn picked(
        &mut self,
        event: &PickListEvent,
        cx: &mut Context<Self>,
        take: impl FnOnce(&mut Asked, String),
    ) {
        if let PickListEvent::Picked(Some(words)) = event {
            take(&mut self.asked, words.to_string());
            self.changed(cx);
        }
    }

    /// The field for the words known as `at`, made when it is first shown.
    fn line(
        &mut self,
        at: &str,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.fields.contains_key(at) {
            let words = self.asked.words(at).cloned().unwrap_or_default();
            let line = cx.new(|cx| {
                let mut line = look.make(window, cx);
                line.set_text(&words, cx);
                line
            });
            let name = at.to_string();
            let heard = cx.subscribe(&line, move |this, _, event, cx| {
                this.told(&name, *event, cx);
            });
            self.fields
                .insert(at.to_string(), (Shape::Line(line), heard));
        }
        self.fields[at].0.draw()
    }

    /// A field of one line with its label and what is wrong with it.
    fn cell(
        &mut self,
        label: &'static str,
        at: &str,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let line = self.line(at, look, window, cx);
        let mistakes = self.mistakes.at(at);
        FormCell::new(label).close().mistakes(mistakes).child(line)
    }

    fn message(&mut self, window: &mut Window, cx: &mut Context<Self>) -> FormCell {
        if !self.fields.contains_key(TEXT) {
            let words = self.asked.text.clone();
            let area = cx.new(|cx| {
                let mut area = FormArea::in_dialog(MESSAGE_HEIGHT, LONGEST_BODY, window, cx);
                area.set_text(&words, cx);
                area
            });
            let heard = cx.subscribe(&area, |this, _, event, cx| this.told(TEXT, *event, cx));
            let field = (Shape::Area(area), heard);
            self.fields.insert(TEXT.to_string(), field);
        }
        let area = self.fields[TEXT].0.draw();
        FormCell::new("Message").close().child(area)
    }

    /// All fields, from top to bottom.
    pub(super) fn form(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(picks) = &self.picks else {
            return Vec::new();
        };
        let (within, button) = (picks.within.clone(), picks.button.clone());
        let pick = |label, field: AnyElement| FormCell::new(label).close().child(field);
        let order = self.cell(
            "Order number",
            "order",
            Look::Counted(LONGEST_ORDER),
            window,
            cx,
        );
        let mut rows = vec![
            beside([order, pick("Pay within", within.into_any_element())]).into_any_element(),
            self.message(window, cx).into_any_element(),
        ];
        let footer = self.cell(
            "Footer",
            "footer",
            Look::Counted(LONGEST_FOOTER),
            window,
            cx,
        );
        let button = pick("Button", button.into_any_element());
        rows.push(beside([button, footer.optional()]).into_any_element());
        rows
    }
}

/// Cells beside each other, all of the same width.
pub(super) fn beside(cells: impl IntoIterator<Item = FormCell>) -> Div {
    let cells = cells.into_iter();
    let cells = cells.map(|cell| div().flex_1().min_w_0().child(cell));
    div().flex().gap(px(GAP)).children(cells)
}
