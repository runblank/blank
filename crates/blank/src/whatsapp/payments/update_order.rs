//! Telling somebody how far their order is.

use blank_protocol::{
    call,
    whatsapp::{Listed, PaymentLine},
};
use blank_ui::whatsapp::Said;
use blank_whatsapp::{Content, OrderState, OrderStatus, rules::message::LONGEST_BODY};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, IntoElement, Render, Subscription,
    Task, Window, div, prelude::*,
};

use super::{
    order::{OrderNow, of_order},
    outgoing::{AboutOrder, Outgoing},
};
use crate::whatsapp::{
    Frame, PlaceView,
    parts::{FormArea, FormCell, Menu, MenuEvent, MenuLine, ask, phone},
    template_form::choice_box::choice_box,
    write::{fields::MESSAGE_HEIGHT, say::Sent},
};

/// How high the field with the state is, and how wide its menu is at least.
const FIELD: f32 = 30.0;
const MENU_WIDTH: f32 = 300.0;

/// How wide the window is.
const WIDTH: f32 = 680.0;

/// The fields. They need a window, so they are made when it is first drawn.
struct Fields {
    menu: Entity<Menu>,
    text: Entity<FormArea>,
    _heard: [Subscription; 2],
}

/// The window that tells the customer another state of their order.
pub struct UpdateOrder {
    out: Outgoing,
    order: String,
    /// How the order stands, once that is known.
    now: Option<OrderNow>,
    state: OrderState,
    /// What the customer reads.
    text: String,
    fields: Option<Fields>,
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
            now: None,
            state,
            fields: None,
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
        self.now = Some(now);
        self.write_to(line.chat, cx);
        cx.notify();
    }

    fn make_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let menu = cx.new(|cx| Menu::new(FIELD, window, cx).min_width(MENU_WIDTH));
        let words = self.text.clone();
        let text = cx.new(|cx| {
            let mut area = FormArea::in_dialog(MESSAGE_HEIGHT, LONGEST_BODY, window, cx);
            area.set_text(&words, cx);
            area
        });
        let heard = [
            cx.subscribe(&menu, |this, _, event, cx| {
                let MenuEvent::Taken(key) = event;
                let mut states = OrderState::ALL.into_iter();
                if let Some(state) = states.find(|state| state.name() == key.as_ref()) {
                    this.choose(state, cx);
                }
            }),
            cx.subscribe(&text, |this, area, _, cx| {
                this.text = area.read(cx).text(cx).to_string();
                cx.notify();
            }),
        ];
        self.fields = Some(Fields {
            menu,
            text,
            _heard: heard,
        });
    }

    /// Chooses another state. The words follow it as long as nobody wrote their own.
    fn choose(&mut self, state: OrderState, cx: &mut Context<Self>) {
        if self.text == self.state.words(&self.order) {
            self.text = state.words(&self.order);
            if let Some(fields) = &self.fields {
                let (area, text) = (&fields.text, &self.text);
                area.update(cx, |area, cx| area.set_text(text, cx));
            }
        }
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

    fn form(&self, fields: &Fields, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (menu, up) = (fields.menu.clone(), fields.menu.read(cx).is_open());
        let state = choice_box("order-state", self.state.name(), false, up, cx);
        let state = state.on_click(cx.listener(move |this, click, window, cx| {
            let steps = this.now.as_ref().map(OrderNow::steps).unwrap_or_default();
            let (chosen, steps) = (this.state.name(), steps.into_iter());
            let steps = steps.map(|step| {
                let here = step.key == chosen;
                MenuLine::from(step.chosen(here))
            });
            let steps = steps.collect();
            menu.update(cx, |menu, cx| menu.toggle(steps, click, window, cx));
        }));
        let state = div().relative().child(state).child(fields.menu.clone());
        let order = FormCell::new(format!("Order {}", self.order)).close();
        let message = FormCell::new("Message").close();
        [order.child(state), message.child(fields.text.clone())]
            .map(IntoElement::into_any_element)
            .into()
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fields.is_none() {
            self.make_fields(window, cx);
        }
        let fields = self.fields.as_ref();
        let form = fields.map(|fields| self.form(fields, cx));
        let says = Said::from(Content::OrderStatus(self.status()));
        let phone = phone("order-phone", self.out.business()).says([says]);
        self.out.window(
            "Update the order",
            WIDTH,
            form.unwrap_or_default(),
            phone,
            cx,
        )
    }
}
