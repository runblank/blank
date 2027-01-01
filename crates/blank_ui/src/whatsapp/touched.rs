use std::collections::HashMap;

use gpui::{App, Context, Entity, ScrollHandle, Subscription, Window, prelude::*};

use super::{Said, colors, offer::SignUp};
use crate::{LongTextInput, LongTextInputEvent, TextInput, TextInputEvent};

/// A question of a flow: its screen and its place on it.
pub(super) type Place = (usize, usize);

/// An answer to a question of a flow that is tapped and not written.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Answer {
    /// The options that are chosen, by their places.
    Options(Vec<usize>),
    /// A day, counted from today.
    Day(i64),
    /// How many files were added.
    Files(u32),
    Yes(bool),
}

/// The field a person writes an answer in.
#[derive(Clone)]
pub(super) enum Field {
    Line(Entity<TextInput>),
    Lines(Entity<LongTextInput>),
}

/// What a person opened and chose on the phone. It is forgotten once the chat says something
/// else.
#[derive(Default)]
pub(super) struct Touched {
    said: Vec<Said>,
    /// The message whose sheet is open, and which button or card of it.
    open: Option<(usize, usize)>,
    /// What was chosen on a sheet, by message.
    chosen: HashMap<usize, usize>,
    /// The form to sign up for offers was answered or closed.
    pub(super) signed: bool,
    /// What that form says.
    form: Option<SignUp>,
    /// How far the cards of a message are pushed aside.
    cards: HashMap<usize, ScrollHandle>,
    /// The card that was brought into sight last, and whether that has still to be done.
    card: Option<usize>,
    card_due: bool,
    /// The screen of the flow that is open.
    pub(super) screen: Option<usize>,
    /// The flow was sent to the business.
    pub(super) answered: bool,
    answers: HashMap<Place, Answer>,
    fields: HashMap<Place, (Field, Subscription)>,
}

impl Touched {
    /// Takes over what the phone shows now.
    pub(super) fn show(&mut self, said: &[Said], form: Option<&SignUp>) {
        if self.said != said || self.form.as_ref() != form {
            self.said = said.to_vec();
            self.form = form.cloned();
            self.signed = false;
            self.open = None;
            self.chosen.clear();
            self.screen = None;
            self.answered = false;
            self.answers.clear();
            self.fields.clear();
        }
    }

    pub(super) fn opened(&self) -> Option<(usize, usize)> {
        self.open
    }

    pub(super) fn open(&mut self, message: usize, card: usize, cx: &mut Context<Self>) {
        self.open = Some((message, card));
        cx.notify();
    }

    pub(super) fn close(&mut self, cx: &mut Context<Self>) {
        // Without an open sheet it was the form that closes.
        if self.open.take().is_none() {
            self.signed = true;
        }
        cx.notify();
    }

    /// Chooses one of the rows of the open sheet, which closes it.
    pub(super) fn choose(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some((message, _)) = self.open.take() {
            self.chosen.insert(message, row);
        }
        cx.notify();
    }

    pub(super) fn chosen(&self, message: usize) -> Option<usize> {
        self.chosen.get(&message).copied()
    }

    /// Has the cards slid to this one the next time they are drawn, when it is another one.
    pub(super) fn bring(&mut self, card: Option<usize>) {
        self.card_due |= card.is_some() && card != self.card;
        self.card = card;
    }

    /// The card that the cards have to be slid to now.
    pub(super) fn take_card(&mut self) -> Option<usize> {
        self.card.filter(|_| std::mem::take(&mut self.card_due))
    }

    pub(super) fn cards(&mut self, message: usize) -> ScrollHandle {
        self.cards.entry(message).or_default().clone()
    }

    pub(super) fn answer(&self, place: Place) -> Option<&Answer> {
        self.answers.get(&place)
    }

    pub(super) fn give(&mut self, place: Place, answer: Answer, cx: &mut Context<Self>) {
        self.answers.insert(place, answer);
        cx.notify();
    }

    /// Something is written in the field of a question.
    pub(super) fn written(&self, place: Place, cx: &App) -> bool {
        self.fields
            .get(&place)
            .is_some_and(|(field, _)| match field {
                Field::Line(field) => !field.read(cx).is_empty(),
                Field::Lines(field) => !field.read(cx).is_empty(),
            })
    }

    /// The field a question is answered in, which keeps its words while the phone is there.
    pub(super) fn field(
        &mut self,
        place: Place,
        kind: FieldKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Field {
        let old = self.fields.get(&place).filter(|(field, _)| match field {
            Field::Line(_) => kind != FieldKind::Lines,
            Field::Lines(_) => kind == FieldKind::Lines,
        });
        if let Some((field, _)) = old {
            return field.clone();
        }
        let (field, changes) = if kind == FieldKind::Lines {
            let high = gpui::px(50.0);
            let field = cx.new(|cx| {
                LongTextInput::new(window, cx)
                    .unboxed(high)
                    .with_ink(colors::ink())
            });
            let changes = cx.subscribe(&field, |_, _, event: &LongTextInputEvent, cx| {
                if matches!(event, LongTextInputEvent::Changed) {
                    cx.notify();
                }
            });
            (Field::Lines(field), changes)
        } else {
            let field = cx.new(|cx| {
                let field = TextInput::new(window, cx).with_ink(colors::ink());
                if kind == FieldKind::Hidden {
                    field.with_hidden()
                } else {
                    field
                }
            });
            let changes = cx.subscribe(&field, |_, _, event: &TextInputEvent, cx| {
                if matches!(event, TextInputEvent::Changed) {
                    cx.notify();
                }
            });
            (Field::Line(field), changes)
        };
        self.fields.insert(place, (field.clone(), changes));
        field
    }
}

/// What can be written in a field.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum FieldKind {
    Line,
    /// A password, drawn as dots.
    Hidden,
    Lines,
}
