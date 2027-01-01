//! Connecting a number, in the browser and back.

use blank_ui::Button;
use gpui::{Context, IntoElement, Render, Window, div, prelude::*, px};

use super::steps::{steps_card, steps_list, steps_page};
use crate::whatsapp::{Frame, PlaceView};

/// What happens when the number stays on the phone.
const ON_PHONE: [&str; 4] = [
    "A page opens in your browser. Press Continue.",
    "Sign in with Facebook and enter your number.",
    "Scan the code with WhatsApp Business on your phone.",
    "Come back here and name the number.",
];

/// The steps that connect a number.
pub struct ConnectView;

impl ConnectView {
    pub fn new(_again: Option<String>, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for ConnectView {}

impl Render for ConnectView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let begin = Button::new("connect-number", "Connect a number");
        let card = steps_card("WhatsApp", cx).child(div().flex().mt(px(16.0)).child(begin));
        steps_page("connect", card, steps_list(&ON_PHONE, None, cx))
    }
}
