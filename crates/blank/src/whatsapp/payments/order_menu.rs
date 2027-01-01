//! The button at an order in a chat: what can be done with the order.

use blank_ui::{Button, icons};
use blank_whatsapp::OrderState;
use gpui::{
    ClickEvent, Context, Entity, EventEmitter, IntoElement, Render, SharedString, Subscription,
    Window, div, prelude::*,
};

use super::order::OrderNow;
use crate::whatsapp::parts::{Menu, MenuEvent};

/// The height of the button.
const BUTTON: f32 = 28.0;

/// What somebody chose for an order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OrderEvent {
    /// Tell the customer that the order is this far.
    Update(OrderState),
}

/// The button of one order.
pub struct OrderMenu {
    /// What the button is called for somebody who can't see it.
    name: SharedString,
    now: OrderNow,
    menu: Option<(Entity<Menu>, Subscription)>,
}

impl EventEmitter<OrderEvent> for OrderMenu {}

impl OrderMenu {
    pub fn new(order: &str, now: OrderNow) -> Self {
        Self {
            name: format!("Order {order}").into(),
            now,
            menu: None,
        }
    }

    /// Takes how the order stands now.
    pub fn set_now(&mut self, now: &OrderNow) {
        if self.now != *now {
            self.now = now.clone();
        }
    }

    /// Closes what is open here. Returns whether there was anything.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        let menu = self.menu.as_ref().map(|(menu, _)| menu);
        let menu = menu.filter(|menu| menu.read(cx).is_open()).cloned();
        menu.map(|menu| menu.update(cx, |menu, cx| menu.close(cx)))
            .is_some()
    }

    fn press(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (menu, _) = self.menu.get_or_insert_with(|| {
            let menu = cx.new(|cx| Menu::new(BUTTON, window, cx));
            let taken = cx.subscribe(&menu, |_, _, event, cx| {
                let MenuEvent::Taken(key) = event;
                let mut states = OrderState::ALL.into_iter();
                if let Some(state) = states.find(|state| state.name() == key.as_ref()) {
                    cx.emit(OrderEvent::Update(state));
                }
            });
            (menu, taken)
        });
        let (menu, lines) = (menu.clone(), self.now.menu());
        menu.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
        cx.notify();
    }
}

impl Render for OrderMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let button = Button::new("order-more", self.name.clone())
            .quiet()
            .icon_only(icons::ELLIPSIS)
            .on_click(cx.listener(Self::press));
        let menu = self.menu.as_ref().map(|(menu, _)| menu.clone());
        div().relative().child(button).children(menu)
    }
}
