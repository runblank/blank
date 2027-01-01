//! Connecting a number, in the browser and back.

use blank_protocol::whatsapp::ConnectBegin;
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles};
use gpui::{
    Context, Div, Entity, Focusable, IntoElement, Render, Subscription, Window, div, prelude::*, px,
};

use super::attempt::{Attempt, AttemptEvent, waiting_line};
use super::number_name::NumberName;
use super::steps::{steps_card, steps_failure, steps_list, steps_page, steps_words};
use super::where_used::where_used;
use crate::whatsapp::{Frame, PlaceView, parts::written_phone};

/// What happens when the number stays on the phone.
const ON_PHONE: [&str; 4] = [
    "A page opens in your browser. Press Continue.",
    "Sign in with Facebook and enter your number.",
    "Scan the code with WhatsApp Business on your phone.",
    "Come back here and name the number.",
];

/// What happens when the number is used only in Blank.
const ONLY_HERE: [&str; 5] = [
    "If this number is on WhatsApp now, delete that account first. In WhatsApp, open Settings, then Account.",
    "A page opens in your browser. Press Continue.",
    "Sign in with Facebook and enter the number.",
    "Enter the code Meta sends to this number.",
    "Come back here and name the number.",
];

/// What is lost when the number leaves the phone.
const ONLY_HERE_LOSES: &str = "Deleting the account also deletes its chats, and Blank won't have a copy. To keep the last 6 months, choose On my phone and in Blank. You can switch later in Settings.";

/// What to do in the browser when the number stays on the phone.
const BROWSER_ON_PHONE: [&str; 4] = [
    "Press Continue and sign in with Facebook.",
    "Enter your WhatsApp number and choose your business.",
    "Open Meta's message in WhatsApp Business and scan the code.",
    "Press Finish and come back here.",
];

/// What to do in the browser when the number is used only in Blank.
const BROWSER_ONLY_HERE: [&str; 4] = [
    "Press Continue and sign in with Facebook.",
    "Choose your business and enter the number.",
    "Enter the code from the text message or the call.",
    "Press Finish and come back here.",
];

/// The steps that connect a number.
pub struct ConnectView {
    frame: Frame,
    /// The name of the number that connects again. It keeps that name.
    again: Option<String>,
    /// The number stays on the phone too, and isn't used only in Blank.
    on_phone: bool,
    attempt: Entity<Attempt>,
    /// The number that is connected now and wants a name.
    connected: Option<Connected>,
    _heard: [Subscription; 2],
}

/// A number that was just connected.
struct Connected {
    number: String,
    phone: String,
    /// The field for its name, made when the window first draws it.
    name: Option<(Entity<NumberName>, Subscription)>,
}

impl ConnectView {
    /// A number that connects again goes straight to the browser.
    pub fn new(again: Option<String>, frame: Frame, cx: &mut Context<Self>) -> Self {
        let attempt = cx.new(|_| Attempt::new(frame.clone()));
        let heard = [
            cx.observe(&attempt, |_, _, cx| cx.notify()),
            cx.subscribe(&attempt, |this, _, event, cx| this.ended(event, cx)),
        ];
        let before = again.as_ref().and_then(|name| {
            let standing = frame.store()?.read(cx).whatsapp()?;
            standing.numbers.iter().find(|one| one.name == *name)
        });
        let mut this = Self {
            on_phone: before.is_none_or(|number| number.on_phone),
            frame,
            again,
            attempt,
            connected: None,
            _heard: heard,
        };
        if this.again.is_some() {
            this.begin(cx);
        }
        this
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        let asked = ConnectBegin {
            on_phone: self.on_phone,
            number: self.again.clone(),
        };
        self.attempt
            .update(cx, |attempt, cx| attempt.begin(asked, cx));
    }

    /// A new number gets a name next. One that connects again has its name already.
    fn ended(&mut self, event: &AttemptEvent, cx: &mut Context<Self>) {
        let AttemptEvent::Connected { number, phone } = event else {
            return;
        };
        if self.again.is_some() {
            self.frame.back(cx);
            return;
        }
        self.connected = Some(Connected {
            number: number.clone(),
            phone: phone.clone(),
            name: None,
        });
        cx.notify();
    }

    /// The choice where the number is used, and the button that begins.
    fn choosing(&self, cx: &mut Context<Self>) -> (Div, Div) {
        let choice = |on_phone: bool, cx: &mut Context<Self>| {
            where_used(on_phone, self.on_phone == on_phone, cx).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.on_phone = on_phone;
                    cx.notify();
                },
            ))
        };
        let choices = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .mt(px(14.0))
            .child(choice(true, cx))
            .child(choice(false, cx));
        let begin = Button::new("connect-number", "Connect a number")
            .on_click(cx.listener(|this, _, _, cx| this.begin(cx)));
        let failure = self.attempt.read(cx).failure();
        let card = steps_card("WhatsApp", cx)
            .child(choices)
            .child(div().flex().mt(px(16.0)).child(begin))
            .children(failure.map(|why| steps_failure(why, cx)));
        let steps = if self.on_phone {
            steps_list(&ON_PHONE, None, cx)
        } else {
            steps_list(&ONLY_HERE, Some(ONLY_HERE_LOSES), cx)
        };
        (card, steps)
    }

    /// The wait for the browser, and what is to be done there.
    fn in_browser(&self, cx: &mut Context<Self>) -> (Div, Div) {
        let attempt = self.attempt.clone();
        let cancel = Button::new("connect-cancel", "Cancel")
            .on_click(move |_, _, cx| attempt.update(cx, |attempt, cx| attempt.cancel(cx)));
        let steps = if self.on_phone {
            &BROWSER_ON_PHONE
        } else {
            &BROWSER_ONLY_HERE
        };
        let card = steps_card("WhatsApp", cx).child(waiting_line(cancel, cx));
        (card, steps_list(steps, None, cx))
    }

    /// The name of the number that was connected.
    fn naming(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<(Div, Div)> {
        let connected = self.connected.as_mut()?;
        let (name, _) = connected.name.get_or_insert_with(|| {
            let (number, frame) = (connected.number.clone(), self.frame.clone());
            let name = cx.new(|cx| NumberName::new(number, frame, window, cx));
            window.focus(&name.focus_handle(cx), cx);
            let named = cx.subscribe(&name, |this, _, _, cx| this.frame.back(cx));
            (name, named)
        });
        let name = name.clone();
        let label = div()
            .mt(px(18.0))
            .mb(px(5.0))
            .text_meta()
            .text_color(cx.theme().colors.soft)
            .child("Name");
        let done = Button::new("connect-done", "Done")
            .working(name.read(cx).is_saving())
            .on_click({
                let name = name.clone();
                move |_, _, cx| name.update(cx, |name, cx| name.save(cx))
            });
        let card = steps_card(written_phone(&connected.phone), cx)
            .child(label)
            .child(name)
            .child(div().flex().mt(px(16.0)).child(done));
        let mut words = vec!["Your team sees this name on every chat."];
        if self.on_phone {
            words.push("Your last 6 months of chats are coming in. Groups stay on your phone.");
        }
        Some((card, steps_words(&words, cx)))
    }
}

impl PlaceView for ConnectView {}

impl Render for ConnectView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (card, steps) = if let Some(naming) = self.naming(window, cx) {
            naming
        } else if self.attempt.read(cx).is_waiting() {
            self.in_browser(cx)
        } else {
            self.choosing(cx)
        };
        steps_page("connect", card, steps)
    }
}
