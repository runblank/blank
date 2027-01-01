//! The field for a value of a template about an order: the account that takes the payment, or
//! how far the order is.

use blank_protocol::{Nothing, call, whatsapp::PaymentAccounts};
use blank_ui::{PickChoice, PickList, PickListEvent, PickListSize};
use blank_whatsapp::OrderState;
use gpui::{
    Context, Entity, EventEmitter, IntoElement, Render, SharedString, Subscription, Task, Window,
    prelude::*,
};

use crate::{
    store::Store,
    whatsapp::{Frame, parts::ask},
};

/// What the value stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderValue {
    /// The name of an account that takes payments.
    Account,
    /// The name of a state of an order.
    State,
}

/// Another one was chosen.
pub struct OrderValueChanged;

/// A field with a list of them.
pub struct OrderValueField {
    list: Entity<PickList>,
    chosen: String,
    _heard: Subscription,
    /// The accounts are on their way.
    _reading: Option<Task<()>>,
}

impl EventEmitter<OrderValueChanged> for OrderValueField {}

impl OrderValueField {
    /// The field with `value` in it. While nothing is chosen, `hint` stands there in grey.
    pub fn new(
        of: OrderValue,
        value: &str,
        hint: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let states = match of {
            OrderValue::Account => Vec::new(),
            OrderValue::State => OrderState::ALL.map(OrderState::name).to_vec(),
        };
        let states = states.into_iter().map(|name| PickChoice::new(name, name));
        let hint = if hint.is_empty() { "None" } else { hint };
        let list = cx.new(|cx| {
            PickList::new(window, cx)
                .with_no_none()
                .with_placeholder(hint.to_string())
                .with_choices(states.collect())
                .with_size(PickListSize::Tall)
        });
        let heard = cx.subscribe(&list, |this, _, event, cx| {
            if let PickListEvent::Picked(Some(name)) = event {
                this.chosen = name.to_string();
                cx.emit(OrderValueChanged);
                cx.notify();
            }
        });
        let frame = Frame::of_store(Store::shared(cx));
        let reading = (of == OrderValue::Account).then(|| {
            ask::<call::WhatsAppPaymentAccounts, _>(&frame, Nothing {}, cx, Self::take_accounts)
        });
        let mut this = Self {
            list,
            chosen: String::new(),
            _heard: heard,
            _reading: reading.flatten(),
        };
        this.set(value, cx);
        this
    }

    /// Takes the accounts that can be used. The first one is chosen at first.
    fn take_accounts(&mut self, told: PaymentAccounts, cx: &mut Context<Self>) {
        let active = told.accounts.into_iter().filter(|account| account.active);
        let names: Vec<String> = active.map(|account| account.name).collect();
        let choices = names
            .iter()
            .map(|name| PickChoice::new(name.clone(), name.clone()));
        let choices = choices.collect();
        self.list
            .update(cx, |list, cx| list.set_choices(choices, cx));
        let chosen = match names.contains(&self.chosen) {
            true => self.chosen.clone(),
            false => names.into_iter().next().unwrap_or_default(),
        };
        self.set(&chosen, cx);
        cx.emit(OrderValueChanged);
    }

    /// What is chosen, by its name. Empty as long as nothing is.
    pub fn value(&self) -> &str {
        &self.chosen
    }

    pub fn set(&mut self, value: &str, cx: &mut Context<Self>) {
        self.chosen = value.to_string();
        let chosen = (!value.is_empty()).then(|| SharedString::from(value.to_string()));
        self.list.update(cx, |list, cx| list.set_chosen(chosen, cx));
        cx.notify();
    }

    pub fn set_bad(&mut self, bad: bool, cx: &mut Context<Self>) {
        self.list.update(cx, |list, cx| list.set_bad(bad, cx));
    }
}

impl Render for OrderValueField {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.list.clone()
    }
}
