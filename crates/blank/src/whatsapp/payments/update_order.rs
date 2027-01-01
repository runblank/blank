//! Telling somebody how far their order is.

use blank_protocol::{
    call,
    whatsapp::{Listed, PaymentLine},
};
use blank_ui::whatsapp::Said;
use blank_whatsapp::{Content, OrderState, OrderStatus};
use gpui::{App, Context, EventEmitter, FocusHandle, IntoElement, Render, Task, Window};

use super::{
    order::{OrderNow, of_order},
    outgoing::{AboutOrder, Outgoing},
};
use crate::whatsapp::{
    Frame, PlaceView,
    parts::{ask, phone},
    write::say::Sent,
};

/// How wide the window is.
const WIDTH: f32 = 680.0;

/// The window that tells the customer another state of their order.
pub struct UpdateOrder {
    out: Outgoing,
    order: String,
    state: OrderState,
    /// What the customer reads.
    text: String,
    reading: Option<Task<()>>,
}

impl EventEmitter<Sent> for UpdateOrder {}

impl UpdateOrder {
    /// The window for an order of which only the number is known.
    pub fn new(order: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let reading = ask::<call::WhatsAppPayments, _>(&frame, of_order(&order), cx, Self::found);
        let mut this = Self::empty(order, OrderState::Processing, frame, cx);
        this.reading = reading;
        this
    }

    fn empty(order: String, state: OrderState, frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            out: Outgoing::new(frame, cx.focus_handle()),
            text: state.words(&order),
            order,
            state,
            reading: None,
        }
    }

    /// Takes the order as the workspace has it.
    fn found(&mut self, found: Listed<PaymentLine>, cx: &mut Context<Self>) {
        let Some(line) = found.rows.into_iter().next() else {
            return;
        };
        let now = OrderNow::from(&line);
        if let Some(next) = now.next().first() {
            self.choose(*next, cx);
        }
        self.write_to(line.chat, cx);
        cx.notify();
    }

    /// Chooses another state, with the words for it.
    fn choose(&mut self, state: OrderState, cx: &mut Context<Self>) {
        self.text = state.words(&self.order);
        self.state = state;
        cx.notify();
    }

    /// The message as it goes out.
    fn status(&self) -> OrderStatus {
        OrderStatus {
            order: self.order.clone(),
            state: self.state,
            text: self.text.trim().to_string(),
            footer: String::new(),
            reason: String::new(),
        }
    }
}

impl AboutOrder for UpdateOrder {
    fn out(&mut self) -> &mut Outgoing {
        &mut self.out
    }

    fn met(&mut self, _cx: &mut Context<Self>) {}
}

impl PlaceView for UpdateOrder {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.out.focus.clone())
    }
}

impl Render for UpdateOrder {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let says = Said::from(Content::OrderStatus(self.status()));
        let phone = phone("order-phone", self.out.business()).says([says]);
        self.out
            .window("Update the order", WIDTH, Vec::new(), phone, cx)
    }
}
