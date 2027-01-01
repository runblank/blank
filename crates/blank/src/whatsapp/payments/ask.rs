//! Asking for a payment in a chat: the window with the order, and the phone beside it.

use std::collections::BTreeMap;

use blank_ui::whatsapp::Said;
use blank_whatsapp::Content;
use gpui::{App, Context, EventEmitter, FocusHandle, IntoElement, Render, Subscription, Window};

use super::{
    ask_fields::Picks,
    asked::{Asked, Item, is_right},
    outgoing::{AboutOrder, Outgoing},
};
use crate::whatsapp::{
    Frame, PlaceView,
    parts::{FormFieldEvent, Mistakes, phone, when::unix_now},
    write::{fields::Shape, say::Sent},
};

/// How wide the window is.
const WIDTH: f32 = 860.0;

/// The window that asks one person for a payment.
pub struct AskForPayment {
    out: Outgoing,
    pub(super) asked: Asked,
    pub(super) mistakes: Mistakes,
    /// The fields that were shown so far, by the name of what stands in them.
    pub(super) fields: BTreeMap<String, (Shape, Subscription)>,
    /// They need a window, so they are made when it is first drawn.
    pub(super) picks: Option<Picks>,
}

impl EventEmitter<Sent> for AskForPayment {}

impl AskForPayment {
    /// The window for the chat with this id, or for the person with this phone number.
    /// `ordered` is the id of the message with the order that is to be paid.
    pub fn new(
        chat: String,
        ordered: Option<String>,
        frame: Frame,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            out: Outgoing::new(frame, cx.focus_handle()),
            asked: Asked::new(ordered.is_some()),
            mistakes: Mistakes::default(),
            fields: BTreeMap::new(),
            picks: None,
        };
        this.write_to(chat, cx);
        this
    }

    /// Something in the order changed.
    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        self.out.changed();
        self.mistakes.set(self.asked.mistakes());
        self.mark(cx);
        cx.notify();
    }

    /// Marks the fields red that are wrong.
    fn mark(&self, cx: &mut Context<Self>) {
        for (at, (shape, _)) in &self.fields {
            let bad = self.mistakes.is_bad(mistakes_of(at));
            let bad = bad && !is_right(at, &shape.text(cx));
            shape.set_bad(bad, cx);
        }
    }

    /// Takes what a field tells.
    pub(super) fn told(&mut self, at: &str, event: FormFieldEvent, cx: &mut Context<Self>) {
        let Some(text) = self.fields.get(at).map(|(shape, _)| shape.text(cx)) else {
            return;
        };
        match event {
            FormFieldEvent::Changed => {
                if let Some(words) = self.asked.words(at)
                    && *words != text
                {
                    *words = text;
                    self.mistakes.typed(mistakes_of(at));
                    self.changed(cx);
                }
            }
            FormFieldEvent::Paused => self.mistakes.paused(),
            FormFieldEvent::Left => {
                let filled = !text.trim().is_empty();
                self.mistakes.left(mistakes_of(at), filled);
            }
            FormFieldEvent::Removed | FormFieldEvent::VariableWanted => {}
        }
        self.mark(cx);
        cx.notify();
    }

    /// Writes the order into its fields again after it changed in another way than by typing,
    /// and forgets the fields of what is no longer in it.
    fn fill_again(&mut self, cx: &mut Context<Self>) {
        let asked = &mut self.asked;
        self.fields.retain(|at, (shape, _)| {
            let words = asked.words(at);
            if let Some(words) = &words {
                shape.set_text(words, cx);
            }
            words.is_some()
        });
        self.changed(cx);
    }

    pub(super) fn add_item(&mut self, cx: &mut Context<Self>) {
        self.asked.items.push(Item::other());
        self.changed(cx);
    }

    pub(super) fn remove_item(&mut self, place: usize, cx: &mut Context<Self>) {
        if self.asked.items.len() > 1 {
            self.asked.items.remove(place);
            self.mistakes.forget("items.");
            self.fill_again(cx);
        }
    }
}

/// The name that the mistakes of the field `at` have: how many and what one costs share the one
/// of their row.
fn mistakes_of(at: &str) -> &str {
    let row = at.strip_suffix(".quantity");
    row.or_else(|| at.strip_suffix(".price")).unwrap_or(at)
}

impl AboutOrder for AskForPayment {
    fn out(&mut self) -> &mut Outgoing {
        &mut self.out
    }

    fn met(&mut self, cx: &mut Context<Self>) {
        let Some(to) = &self.out.to else {
            return;
        };
        self.asked.deliver_to.name = to.chat.person.clone();
        self.fill_again(cx);
    }
}

impl PlaceView for AskForPayment {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.out.focus.clone())
    }
}

impl Render for AskForPayment {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.picks.is_none() {
            self.make_picks(window, cx);
        }
        let form = self.form(window, cx);
        let says = Said::from(Content::Payment(Box::new(self.asked.payment(unix_now()))));
        let phone = phone("payment-phone", self.out.business()).says([says]);
        let send = self.out.send_button(false);
        let title = "Ask for a payment";
        self.out.window(title, WIDTH, form, phone, send, cx)
    }
}
