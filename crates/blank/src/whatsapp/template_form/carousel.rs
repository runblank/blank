//! The fields of cards to slide through: what every card has, and the card that is open.

use blank_ui::{PickChoice, PickList};
use blank_whatsapp::{
    ButtonKind, Carousel, CarouselCard, TemplateKind,
    rules::{
        address::LONGEST_ADDRESS,
        template::{LONGEST_CARD, LONGEST_CARD_BUTTON},
    },
};
use gpui::{AnyElement, Context, Div, Entity, Window, div, prelude::*};

use super::{TemplateForm, button_row::LONGEST_PHONE, fields::Offer};
use crate::whatsapp::parts::{CardChips, CardClick, FormCell, form_section};

/// What stands in front of the name of every field of a card.
const OF_CARD: &str = "kind.cards.";

/// The buttons a card can have, with the words of the choice.
const BUTTONS: [(ButtonKind, &str); 3] = [
    (ButtonKind::Reply, "Quick reply"),
    (ButtonKind::Website, "Visit website"),
    (ButtonKind::PhoneNumber, "Call phone number"),
];
const NO_BUTTON: &str = "None";

/// The name of a field of the card at `place`.
fn of_card(place: usize, field: &str) -> String {
    format!("{OF_CARD}{place}.{field}")
}

impl TemplateForm {
    /// The sections of cards to slide through.
    pub(super) fn carousel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Div> {
        let TemplateKind::Carousel(carousel) = &self.template.kind else {
            return Vec::new();
        };
        let (video, has_text) = (carousel.video, carousel.has_text);
        let (buttons, count) = (carousel.buttons, carousel.cards.len());
        let header = self.choice(
            "kind.video",
            ["Image", "Video"],
            if video { "Video" } else { "Image" },
            |this, name, cx| this.set_video(name == "Video", cx),
            window,
            cx,
        );
        let text = self.choice(
            "kind.has_text",
            ["Yes", "No"],
            if has_text { "Yes" } else { "No" },
            |this, name, cx| {
                this.change_cards(|carousel| carousel.has_text = name == "Yes", cx);
            },
            window,
            cx,
        );
        let first = self.card_button(0, buttons[0], window, cx);
        let second = self.card_button(1, buttons[1], window, cx);
        let open = self.card.min(count.saturating_sub(1));
        let bad = (0..count).filter(|place| self.mistakes.is_bad_in(&of_card(*place, "")));
        let chips = CardChips {
            count,
            open,
            bad: bad.collect(),
        };
        let click = cx.listener(|this, click: &CardClick, _, cx| this.card_clicked(*click, cx));
        let chips = chips.draw(move |clicked, window, cx| click(&clicked, window, cx), cx);
        let cards = self.cell("Cards", "kind.cards", cx).columns(4);
        let about = form_section(false, cx)
            .child(FormCell::new("Header of every card").child(header))
            .child(FormCell::new("Text on every card").child(text))
            .child(first)
            .child(second);
        let mut section = form_section(false, cx).child(cards.child(chips));
        if open < count {
            section = section.children(self.card_fields(open, window, cx));
        }
        vec![about, section]
    }

    /// A field with a few words to choose from.
    pub(super) fn choice<const COUNT: usize>(
        &mut self,
        at: &str,
        names: [&'static str; COUNT],
        chosen: &'static str,
        picked: impl Fn(&mut Self, &str, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<PickList> {
        let choices = names.map(|name| PickChoice::new(name, name));
        self.pick(at, Offer::new(choices, chosen), picked, window, cx)
    }

    /// The field for the first or the second button of every card.
    fn card_button(
        &mut self,
        side: usize,
        kind: Option<ButtonKind>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let none = (side == 1).then_some(NO_BUTTON);
        let names = none.into_iter().chain(BUTTONS.map(|(_, name)| name));
        let chosen = BUTTONS.iter().find(|(known, _)| Some(*known) == kind);
        let chosen = chosen.map(|(_, name)| *name).or(none).unwrap_or_default();
        let at = format!("kind.buttons.{side}");
        let list = self.pick(
            &at,
            Offer::new(names.map(|name| PickChoice::new(name, name)), chosen),
            move |this, name, cx| this.set_card_button(side, name, cx),
            window,
            cx,
        );
        let label = match side {
            0 => "First button of every card",
            _ => "Second button of every card",
        };
        self.cell(label, &at, cx).child(list)
    }

    /// Gives every card another button. What stood behind the one before doesn't belong to it.
    fn set_card_button(&mut self, side: usize, name: &str, cx: &mut Context<Self>) {
        let kind = BUTTONS.iter().find(|(_, known)| *known == name);
        self.forget_fields(OF_CARD);
        self.change_cards(
            |carousel| {
                carousel.buttons[side] = kind.map(|(kind, _)| *kind);
                for card in &mut carousel.cards {
                    card.values[side].clear();
                }
            },
            cx,
        );
    }

    /// Gives every card a video or a picture.
    fn set_video(&mut self, video: bool, cx: &mut Context<Self>) {
        self.change_cards(
            |carousel| {
                carousel.video = video;
                for card in &mut carousel.cards {
                    card.file = None;
                }
            },
            cx,
        );
        self.stop_uploads(cx);
    }

    fn change_cards(&mut self, change: impl FnOnce(&mut Carousel), cx: &mut Context<Self>) {
        if let TemplateKind::Carousel(carousel) = &mut self.template.kind {
            change(carousel);
            self.changed(cx);
        }
    }

    fn card_clicked(&mut self, click: CardClick, cx: &mut Context<Self>) {
        let TemplateKind::Carousel(carousel) = &mut self.template.kind else {
            return;
        };
        let cards = &mut carousel.cards;
        match click {
            CardClick::Open(place) => {
                self.card = place;
                cx.notify();
                return;
            }
            CardClick::Add => {
                self.card = cards.len();
                cards.push(CarouselCard::default());
            }
            CardClick::Remove(place) => {
                if place >= cards.len() {
                    return;
                }
                cards.remove(place);
                if self.card > place || self.card == cards.len() {
                    self.card = self.card.saturating_sub(1);
                }
                self.mistakes.forget(OF_CARD);
            }
        }
        self.stop_uploads(cx);
        self.forget_fields(OF_CARD);
        self.changed(cx);
    }

    /// The fields of the card at `place`.
    fn card_fields(
        &mut self,
        place: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let TemplateKind::Carousel(carousel) = &self.template.kind else {
            return Vec::new();
        };
        let (has_text, buttons) = (carousel.has_text, carousel.buttons);
        let label = match carousel.video {
            true => "Sample video",
            false => "Sample image",
        };
        let mut all = vec![self.file_cell(label, of_card(place, "file"), cx)];
        if has_text {
            all.push(self.kind_line("Text", &of_card(place, "text"), LONGEST_CARD, window, cx));
        }
        let mut all: Vec<AnyElement> = all.into_iter().map(IntoElement::into_any_element).collect();
        for (side, kind) in buttons.iter().enumerate() {
            let Some(kind) = kind else { continue };
            let label = match (side, buttons[1]) {
                (0, None) => "Button text",
                (0, Some(_)) => "First button text",
                _ => "Second button text",
            };
            let at = of_card(place, &format!("labels.{side}"));
            let text = self.kind_line(label, &at, LONGEST_CARD_BUTTON, window, cx);
            let behind = match kind {
                ButtonKind::Website => Some(("Website URL", LONGEST_ADDRESS)),
                ButtonKind::PhoneNumber => Some(("Phone number", LONGEST_PHONE)),
                _ => None,
            };
            let at = of_card(place, &format!("values.{side}"));
            all.push(text.into_any_element());
            all.push(match behind {
                Some((label, most)) => {
                    let value = self.kind_line(label, &at, most, window, cx);
                    value.into_any_element()
                }
                None => div().col_span(2).into_any_element(),
            });
        }
        all
    }

    /// Opens the card that the field at `at` belongs to.
    pub(super) fn open_card_of(&mut self, at: &str) {
        let place = at.strip_prefix(OF_CARD).and_then(|at| at.split_once('.'));
        if let Some(place) = place.and_then(|(place, _)| place.parse().ok()) {
            self.card = place;
        }
    }
}
