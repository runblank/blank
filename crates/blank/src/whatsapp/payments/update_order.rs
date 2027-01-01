//! Telling somebody how far their order is.

use blank_protocol::{
    call,
    whatsapp::{Listed, Part, PaymentLine, WhatsAppNews},
};
use blank_ui::whatsapp::Said;
use blank_whatsapp::{
    ChangeOrder, Content, OrderState, OrderStatus, Refusal,
    refusals::selling::no_cancel_when_paid,
    rules::{
        message::{LONGEST_BODY, LONGEST_FOOTER},
        selling::LONGEST_REASON,
    },
};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, IntoElement, Render, SharedString,
    Subscription, Task, Window, div, prelude::*,
};

use super::{
    order::{OrderNow, of_order},
    outgoing::{AboutOrder, Outgoing},
};
use crate::whatsapp::{
    Frame, PlaceView,
    parts::{FormArea, FormCell, FormText, Menu, MenuEvent, MenuLine, ask, phone},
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
    reason: Entity<FormText>,
    footer: Entity<FormText>,
    _heard: [Subscription; 4],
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
        let mut this = Self::empty(order, OrderState::Processing, frame, cx);
        this.read(cx);
        this
    }

    /// The window for an order that stands like this in a chat, to put it in `state`.
    pub fn in_chat(
        chat: String,
        order: String,
        now: OrderNow,
        state: OrderState,
        frame: Frame,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::empty(order, state, frame, cx);
        this.now = Some(now);
        this.write_to(chat, cx);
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

    fn read(&mut self, cx: &mut Context<Self>) {
        let asked = of_order(&self.order);
        self.reading = ask::<call::WhatsAppPayments, _>(&self.out.frame, asked, cx, Self::found);
    }

    /// Takes the order as the workspace has it. Somebody may have paid it meanwhile.
    fn found(&mut self, found: Listed<PaymentLine>, cx: &mut Context<Self>) {
        let Some(line) = found.rows.into_iter().next() else {
            return;
        };
        if let Some(now) = &mut self.now {
            now.state = line.state;
            cx.notify();
            return;
        }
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
        let mut counted = |max| cx.new(|cx| FormText::counted(max, window, cx).in_dialog());
        let (reason, footer) = (counted(LONGEST_REASON), counted(LONGEST_FOOTER));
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
                this.changed(cx);
            }),
            cx.subscribe(&reason, |this, _, _, cx| this.changed(cx)),
            cx.subscribe(&footer, |this, _, _, cx| this.changed(cx)),
        ];
        self.fields = Some(Fields {
            menu,
            text,
            reason,
            footer,
            _heard: heard,
        });
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.out.changed();
        cx.notify();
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
        self.changed(cx);
    }

    /// What can't be told the customer.
    fn wrong(&self) -> Option<Refusal> {
        let paid = self.now.as_ref().is_some_and(OrderNow::was_paid);
        (paid && self.state == OrderState::Canceled).then(no_cancel_when_paid)
    }

    /// The message as it goes out.
    fn status(&self, cx: &App) -> OrderStatus {
        let text = |field: fn(&Fields) -> &Entity<FormText>| {
            let field = self.fields.as_ref().map(field);
            field.map_or("", |field| field.read(cx).text(cx)).trim()
        };
        let canceled = self.state == OrderState::Canceled;
        let reason = text(|fields| &fields.reason);
        OrderStatus {
            order: self.order.clone(),
            state: self.state,
            text: self.text.trim().to_string(),
            footer: text(|fields| &fields.footer).to_string(),
            reason: if canceled { reason } else { "" }.to_string(),
        }
    }

    fn is_ready(&self) -> bool {
        self.now.is_some() && self.wrong().is_none() && !self.text.trim().is_empty()
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if !self.is_ready() {
            return;
        }
        let status = self.status(cx);
        let change = ChangeOrder {
            order: status.order,
            state: status.state,
            text: Some(status.text),
            reason: status.reason,
            footer: status.footer,
        };
        self.send_with::<ChangeOrder>(&change, cx);
    }

    fn form(&self, fields: &Fields, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let wrong = self.wrong();
        let (menu, up) = (fields.menu.clone(), fields.menu.read(cx).is_open());
        let state = choice_box("order-state", self.state.name(), wrong.is_some(), up, cx);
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
        let canceled = self.state == OrderState::Canceled;
        let reason = canceled.then(|| {
            let cell = FormCell::new("Reason on the order page").close();
            cell.optional().child(fields.reason.clone())
        });
        let cells = [
            Some(
                FormCell::new(format!("Order {}", self.order))
                    .close()
                    .mistakes(&wrong)
                    .child(state),
            ),
            Some(FormCell::new("Message").close().child(fields.text.clone())),
            reason,
            Some(
                FormCell::new("Footer")
                    .close()
                    .optional()
                    .child(fields.footer.clone()),
            ),
        ];
        let cells = cells.into_iter().flatten();
        cells.map(IntoElement::into_any_element).collect()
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

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Payments) {
            self.read(cx);
        }
        self.chats_changed(news, cx);
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.out.waits()
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.out.why()
    }

    fn has_words(&self) -> bool {
        true
    }
}

impl Render for UpdateOrder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fields.is_none() {
            self.make_fields(window, cx);
        }
        let fields = self.fields.as_ref();
        let form = fields.map(|fields| self.form(fields, cx));
        let says = Said::from(Content::OrderStatus(self.status(cx)));
        let phone = phone("order-phone", self.out.business()).says([says]);
        let send = self.out.send_button(self.is_ready());
        let send = send.on_click(cx.listener(|this, _, _, cx| this.send(cx)));
        self.out.window(
            "Update the order",
            WIDTH,
            form.unwrap_or_default(),
            phone,
            send,
            cx,
        )
    }
}
