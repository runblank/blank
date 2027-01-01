//! Connecting a number, in the browser and back.

use blank_ui::Button;
use gpui::{Context, Div, IntoElement, Render, Window, div, prelude::*, px};

use super::steps::{steps_card, steps_list, steps_page};
use super::where_used::where_used;
use crate::whatsapp::{Frame, PlaceView};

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

/// The steps that connect a number.
pub struct ConnectView {
    /// The number stays on the phone too, and isn't used only in Blank.
    on_phone: bool,
}

impl ConnectView {
    pub fn new(_again: Option<String>, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { on_phone: true }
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
        let card = steps_card("WhatsApp", cx).child(choices).child(
            div()
                .flex()
                .mt(px(16.0))
                .child(Button::new("connect-number", "Connect a number")),
        );
        let steps = if self.on_phone {
            steps_list(&ON_PHONE, None, cx)
        } else {
            steps_list(&ONLY_HERE, Some(ONLY_HERE_LOSES), cx)
        };
        (card, steps)
    }
}

impl PlaceView for ConnectView {}

impl Render for ConnectView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (card, steps) = self.choosing(cx);
        steps_page("connect", card, steps)
    }
}
