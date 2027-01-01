//! One account that takes payments, in Settings.

use blank_protocol::whatsapp::PaymentAccount;
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons};
use blank_whatsapp::RemovePaymentAccount;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, IntoElement, MouseDownEvent, Pixels,
    Point, Render, SharedString, Subscription, Window, div, prelude::*, px,
};

use super::service_name;
use crate::whatsapp::{
    Frame,
    parts::{
        Menu, MenuChoice, MenuEvent, MenuLine, StateMark, StateTone, popup_frame, popup_under,
        pressed_at,
    },
    settings::{doing::run, setting_row},
};

/// The height of the button that opens the menu.
const BUTTON: f32 = 28.0;

/// The row of one account.
pub(super) struct AccountRow {
    frame: Frame,
    pub(super) account: PaymentAccount,
    /// The menu behind the three dots, made when it is opened for the first time.
    menu: Option<(Entity<Menu>, Subscription)>,
    /// Blank asks once whether to remove it.
    asks: bool,
    /// Where the press was that closed the question.
    closed_by: Option<Point<Pixels>>,
    /// Why it couldn't be connected or removed.
    failure: Option<SharedString>,
}

impl AccountRow {
    pub(super) fn new(account: PaymentAccount, frame: Frame) -> Self {
        Self {
            frame,
            account,
            menu: None,
            asks: false,
            closed_by: None,
            failure: None,
        }
    }

    pub(super) fn set_account(&mut self, account: PaymentAccount, cx: &mut Context<Self>) {
        if self.account != account {
            self.account = account;
            self.failure = None;
            cx.notify();
        }
    }

    /// Says in the row what went wrong, or nothing any more.
    pub(super) fn set_failure(&mut self, why: Option<String>, cx: &mut Context<Self>) {
        self.failure = why.map(SharedString::from);
        cx.notify();
    }

    /// Closes what is open in the row. Returns whether anything was.
    pub(super) fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let menu = self.menu.as_ref().map(|(menu, _)| menu.clone());
        let menu = menu.filter(|menu| menu.read(cx).is_open());
        let was_open = self.asks || menu.is_some();
        if let Some(menu) = menu {
            menu.update(cx, |menu, cx| menu.close(cx));
        }
        self.asks = false;
        cx.notify();
        was_open
    }

    fn press_more(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let closed = self.closed_by.take();
        if closed.is_some_and(|place| pressed_at(click) == Some(place)) {
            return;
        }
        let (menu, _) = self.menu.get_or_insert_with(|| {
            let menu = cx.new(|cx| Menu::new(BUTTON, window, cx));
            let taken = cx.subscribe(&menu, |this, _, _: &MenuEvent, cx| {
                this.asks = true;
                this.failure = None;
                cx.notify();
            });
            (menu, taken)
        });
        let menu = menu.clone();
        let remove = MenuChoice::new("remove", "Remove").dangerous();
        let lines = vec![MenuLine::from(remove)];
        menu.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
        cx.notify();
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        self.asks = false;
        let with = RemovePaymentAccount {
            account: self.account.name.clone(),
        };
        run::<RemovePaymentAccount, _>(&self.frame, &with, cx, |this, refused, cx| {
            let first = refused.into_iter().next();
            this.set_failure(first.map(|refusal| refusal.why), cx);
        });
        cx.notify();
    }

    /// The question before it is removed, with what that means for the orders.
    fn question(&self, cx: &mut Context<Self>) -> AnyElement {
        let words = match self.account.waiting {
            0 => "People can't pay new orders this way anymore. Paid orders stay as they are."
                .to_string(),
            1 => "1 order is waiting to be paid here. If you remove this, people can't pay it."
                .to_string(),
            many => format!(
                "{many} orders are waiting to be paid here. If you remove this, people can't pay \
                 them."
            ),
        };
        let remove = Button::new("remove-account", "Remove").plain().full();
        popup_frame(cx)
            .w(px(262.0))
            .pt(px(12.0))
            .px(px(14.0))
            .pb(px(14.0))
            .line_height(px(19.0))
            .child(div().mb(px(9.0)).child(words))
            .child(remove.on_click(cx.listener(|this, _, _, cx| this.remove(cx))))
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.asks = false;
                this.closed_by = Some(event.position);
                cx.notify();
            }))
            .into_any_element()
    }
}

impl Render for AccountRow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let account = &self.account;
        let service = service_name(&account.service);
        let under = match &account.upi_id {
            Some(upi_id) => format!("{service}, {upi_id}"),
            None => service.to_string(),
        };
        let failure = self.failure.clone().map(|why| {
            let why = div().mt(px(4.0)).text_meta().child(why);
            why.text_color(colors.bad)
        });
        let named = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.ink)
                    .child(account.name.clone()),
            )
            .child(div().truncate().text_color(colors.soft).child(under))
            .children(failure);
        let state = match (account.active, account.needs_testing) {
            (true, _) => StateMark::new(StateTone::Good, "Active"),
            (false, true) => StateMark::new(StateTone::Waits, "Needs testing"),
            (false, false) => StateMark::new(StateTone::Bad, "Needs connecting"),
        };
        let menu = self.menu.as_ref().map(|(menu, _)| menu.clone());
        let question = self.asks.then(|| popup_under(BUTTON, self.question(cx)));
        let more = Button::new("account-more", format!("More for {}", account.name))
            .quiet()
            .icon_only(icons::ELLIPSIS)
            .on_click(cx.listener(Self::press_more));
        let more = div()
            .relative()
            .flex_none()
            .child(more)
            .children(menu)
            .children(question);
        setting_row(11.0, cx).child(named).child(state).child(more)
    }
}
