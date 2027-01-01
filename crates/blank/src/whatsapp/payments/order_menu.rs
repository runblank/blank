//! The button at an order in a chat: what can be done with the order, and giving money back.

use blank_ui::{Button, icons};
use blank_whatsapp::{Money, OrderState, RefundSpeed};
use gpui::{
    ClickEvent, Context, Entity, EventEmitter, Focusable, IntoElement, Pixels, Point, Render,
    SharedString, Subscription, Window, div, prelude::*,
};

use super::{
    order::{OrderNow, REFUND},
    refund::{RefundAsked, RefundEvent},
};
use crate::whatsapp::parts::{Menu, MenuEvent, popup_under, pressed_at};

/// The height of the button.
const BUTTON: f32 = 28.0;

/// What somebody chose for an order.
#[derive(Clone, Debug, PartialEq)]
pub enum OrderEvent {
    /// Tell the customer that the order is this far.
    Update(OrderState),
    /// Give money back.
    Refund {
        /// The number of what came again and goes back. Missing when it is the order's own.
        again: Option<String>,
        /// How much, in the whole unit of the currency.
        amount: f64,
        speed: RefundSpeed,
    },
}

/// The button of one order.
pub struct OrderMenu {
    /// What the button is called for somebody who can't see it.
    name: SharedString,
    paid: Money,
    now: OrderNow,
    menu: Option<(Entity<Menu>, Subscription)>,
    refund: Option<(Entity<RefundAsked>, Subscription)>,
    /// What that question is about, as in [`OrderEvent::Refund`]. It stays the same when somebody
    /// else gives that back meanwhile.
    again: Option<String>,
    /// Where the press was that closed the question about the refund.
    closed_by: Option<Point<Pixels>>,
}

impl EventEmitter<OrderEvent> for OrderMenu {}

impl OrderMenu {
    pub fn new(order: &str, paid: Money, now: OrderNow) -> Self {
        Self {
            name: format!("Order {order}").into(),
            paid,
            now,
            menu: None,
            refund: None,
            again: None,
            closed_by: None,
        }
    }

    /// Takes how the order stands now.
    pub fn set_now(&mut self, now: &OrderNow, cx: &mut Context<Self>) {
        if self.now == *now {
            return;
        }
        self.now = now.clone();
        if let Some((asked, _)) = &self.refund {
            let left = now.left(&self.paid, self.again.as_deref());
            asked.update(cx, |asked, cx| asked.set_left(left, cx));
        }
    }

    /// Closes what is open here. Returns whether there was anything.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        if self.refund.take().is_some() {
            return true;
        }
        let menu = self.menu.as_ref().map(|(menu, _)| menu);
        let menu = menu.filter(|menu| menu.read(cx).is_open()).cloned();
        menu.map(|menu| menu.update(cx, |menu, cx| menu.close(cx)))
            .is_some()
    }

    fn press(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let closed = self.closed_by.take();
        if closed.is_some_and(|place| pressed_at(click) == Some(place)) {
            return;
        }
        let (menu, _) = self.menu.get_or_insert_with(|| {
            let menu = cx.new(|cx| Menu::new(BUTTON, window, cx));
            let taken = cx.subscribe_in(&menu, window, |this, _, event, window, cx| {
                let MenuEvent::Taken(key) = event;
                this.take(key, window, cx);
            });
            (menu, taken)
        });
        let (menu, lines) = (menu.clone(), self.now.menu(&self.paid));
        menu.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
        cx.notify();
    }

    fn take(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if key == REFUND {
            self.ask_refund(window, cx);
            return;
        }
        let mut states = OrderState::ALL.into_iter();
        if let Some(state) = states.find(|state| state.name() == key) {
            cx.emit(OrderEvent::Update(state));
        }
    }

    fn ask_refund(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.again = self.now.goes_first(&self.paid);
        let left = self.now.left(&self.paid, self.again.as_deref());
        let paid = self.paid.clone();
        let asked = cx.new(|cx| RefundAsked::new(paid, left, window, cx));
        window.focus(&asked.focus_handle(cx), cx);
        let heard = cx.subscribe(&asked, |this, _, event, cx| match event {
            RefundEvent::Refund(amount, speed) => {
                cx.emit(OrderEvent::Refund {
                    again: this.again.clone(),
                    amount: *amount,
                    speed: *speed,
                });
            }
            RefundEvent::Left(place) => {
                this.refund = None;
                this.closed_by = Some(*place);
                cx.notify();
            }
        });
        self.refund = Some((asked, heard));
        cx.notify();
    }

    /// Closes the question about the refund when nothing stood in its way, or says in it what
    /// did. Returns whether the question is still there to say it.
    pub fn refund_ended(&mut self, refused: Option<SharedString>, cx: &mut Context<Self>) -> bool {
        cx.notify();
        let Some(why) = refused else {
            return self.refund.take().is_some();
        };
        let asked = self.refund.as_ref().map(|(asked, _)| asked.clone());
        let said = asked.map(|asked| asked.update(cx, |asked, cx| asked.refuse(why, cx)));
        said.is_some()
    }
}

impl Render for OrderMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let button = Button::new("order-more", self.name.clone())
            .quiet()
            .icon_only(icons::ELLIPSIS)
            .on_click(cx.listener(Self::press));
        let menu = self.menu.as_ref().map(|(menu, _)| menu.clone());
        let refund = self.refund.as_ref().map(|(asked, _)| asked.clone());
        div()
            .relative()
            .child(button)
            .children(menu)
            .children(refund.map(|refund| popup_under(BUTTON, refund)))
    }
}
