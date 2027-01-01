//! Taking a number off the phone, so that it is only in Blank.

use blank_protocol::whatsapp::ConnectBegin;
use blank_ui::Button;
use gpui::{
    Context, Div, Entity, IntoElement, Render, SharedString, Subscription, Window, div, prelude::*,
    px,
};

use super::attempt::{Attempt, AttemptEvent, waiting_line};
use super::steps::{steps_card, steps_failure, steps_list, steps_page};
use crate::whatsapp::{Frame, PlaceView, parts::written_phone};

/// What to do on the phone before.
const ON_THE_PHONE: [&str; 4] = [
    "On the phone, open WhatsApp Business and go to Settings, then Account.",
    "Open Business Platform and press Disconnect Account.",
    "Go back to Account and delete the account.",
    "Press Continue here and enter the code Meta sends to this number.",
];

/// What is lost by it.
const LOSES: &str = "This deletes the chats on your phone. The ones in Blank stay.";

/// What to do in the browser then.
const IN_BROWSER: [&str; 3] = [
    "Press Continue and sign in with Facebook.",
    "Enter the code from the text message or the call.",
    "Press Finish and come back here.",
];

/// The steps that move one number.
pub struct MoveNumber {
    frame: Frame,
    /// The name the number has, and keeps.
    number: String,
    attempt: Entity<Attempt>,
    _heard: [Subscription; 2],
}

impl MoveNumber {
    pub fn new(number: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let attempt = cx.new(|_| Attempt::new(frame.clone()));
        let heard = [
            cx.observe(&attempt, |_, _, cx| cx.notify()),
            cx.subscribe(&attempt, |this, _, event, cx| {
                if let AttemptEvent::Connected { .. } = event {
                    this.frame.back(cx);
                }
            }),
        ];
        Self {
            frame,
            number,
            attempt,
            _heard: heard,
        }
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        let asked = ConnectBegin {
            on_phone: false,
            number: Some(self.number.clone()),
        };
        self.attempt
            .update(cx, |attempt, cx| attempt.begin(asked, cx));
    }

    /// The phone number that moves.
    fn phone(&self, cx: &Context<Self>) -> SharedString {
        let standing = self
            .frame
            .store()
            .and_then(|store| store.read(cx).whatsapp());
        standing
            .and_then(|now| now.numbers.iter().find(|one| one.name == self.number))
            .map(|one| written_phone(&one.phone).into())
            .unwrap_or_default()
    }
}

impl PlaceView for MoveNumber {}

impl Render for MoveNumber {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let card = steps_card(self.phone(cx), cx);
        let attempt = self.attempt.read(cx);
        let (card, steps): (Div, Div) = if attempt.is_waiting() {
            let attempt = self.attempt.clone();
            let cancel = Button::new("move-cancel", "Cancel")
                .on_click(move |_, _, cx| attempt.update(cx, |attempt, cx| attempt.cancel(cx)));
            (
                card.child(waiting_line(cancel, cx)),
                steps_list(&IN_BROWSER, None, cx),
            )
        } else {
            let failure = attempt.failure().map(|why| steps_failure(why, cx));
            let begin = Button::new("move-continue", "Continue")
                .on_click(cx.listener(|this, _, _, cx| this.begin(cx)));
            (
                card.child(div().flex().mt(px(16.0)).child(begin))
                    .children(failure),
                steps_list(&ON_THE_PHONE, Some(LOSES), cx),
            )
        };
        steps_page("move-number", card, steps)
    }
}
