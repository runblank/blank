use std::collections::HashMap;

use gpui::{Context, ScrollHandle};

use super::Said;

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
}

impl Touched {
    /// Takes over what the chat says now.
    pub(super) fn show(&mut self, said: &[Said]) {
        if self.said != said {
            self.said = said.to_vec();
            self.open = None;
            self.chosen.clear();
            self.screen = None;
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
}
