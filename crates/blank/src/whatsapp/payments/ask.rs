//! Asking for a payment in a chat: the window with the order, and the phone beside it.

use blank_ui::whatsapp::Said;
use blank_whatsapp::Content;
use gpui::{App, Context, EventEmitter, FocusHandle, IntoElement, Render, Window};

use super::{
    asked::Asked,
    outgoing::{AboutOrder, Outgoing},
};
use crate::whatsapp::{Frame, PlaceView, parts::phone, write::say::Sent};

/// How wide the window is.
const WIDTH: f32 = 860.0;

/// The window that asks one person for a payment.
pub struct AskForPayment {
    out: Outgoing,
    asked: Asked,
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
        };
        this.write_to(chat, cx);
        this
    }
}

impl AboutOrder for AskForPayment {
    fn out(&mut self) -> &mut Outgoing {
        &mut self.out
    }

    fn met(&mut self, _cx: &mut Context<Self>) {}
}

impl PlaceView for AskForPayment {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.out.focus.clone())
    }
}

impl Render for AskForPayment {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let says = Said::from(Content::Payment(Box::new(self.asked.payment())));
        let phone = phone("payment-phone", self.out.business()).says([says]);
        let send = self.out.send_button(false);
        let title = "Ask for a payment";
        self.out.window(title, WIDTH, Vec::new(), phone, send, cx)
    }
}
