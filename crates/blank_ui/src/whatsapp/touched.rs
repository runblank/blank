use std::collections::HashMap;

use gpui::{Context, ScrollHandle};

use super::Said;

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

/// What a person opened and chose on the phone. It is forgotten once the chat says something
/// else.
#[derive(Default)]
pub(super) struct Touched {
    said: Vec<Said>,
    /// The message whose sheet is open, and which button or card of it.
    open: Option<(usize, usize)>,
    /// What was chosen on a sheet, by message.
    chosen: HashMap<usize, usize>,
    /// How far the cards of a message are pushed aside.
    cards: HashMap<usize, ScrollHandle>,
    /// The screen of the flow that is open.
    pub(super) screen: Option<usize>,
    answers: HashMap<Place, Answer>,
}

impl Touched {
    /// Takes over what the chat says now.
    pub(super) fn show(&mut self, said: &[Said]) {
        if self.said != said {
            self.said = said.to_vec();
            self.open = None;
            self.chosen.clear();
            self.screen = None;
            self.answers.clear();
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
        self.open = None;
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
}
