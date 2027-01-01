use gpui::Context;

use super::Said;

/// What a person opened and chose on the phone. It is forgotten once the chat says something
/// else.
#[derive(Default)]
pub(super) struct Touched {
    said: Vec<Said>,
    /// The message whose sheet is open, and which button or card of it.
    open: Option<(usize, usize)>,
}

impl Touched {
    /// Takes over what the chat says now.
    pub(super) fn show(&mut self, said: &[Said]) {
        if self.said != said {
            self.said = said.to_vec();
            self.open = None;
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
}
