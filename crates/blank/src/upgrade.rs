//! The upgrade page for moving a business to Cloud.

use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::{BackLink, Button, Mark, MarkKind, TextStyles, icons, sizes};
use gpui::{
    App, Context, Div, EventEmitter, FocusHandle, FontWeight, Hsla, IntoElement, KeyBinding,
    Render, ScrollHandle, Stateful, Window, div, prelude::*, px, svg,
};

use crate::actions::{FormActivate, MoveDown, MoveUp};
use crate::plan::{MAX_SEATS, PaymentState, Prices, UpgradeState, money};
use crate::room::Room;

/// Registers the upgrade page's key bindings under `CloudSeats` and `CloudControl`.
pub fn bind_cloud_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", FormActivate, Some("CloudControl")),
        KeyBinding::new("space", FormActivate, Some("CloudControl")),
        KeyBinding::new("enter", FormActivate, Some("CloudSeats")),
        KeyBinding::new("space", FormActivate, Some("CloudSeats")),
        KeyBinding::new("up", MoveUp, Some("CloudSeats")),
        KeyBinding::new("down", MoveDown, Some("CloudSeats")),
    ]);
}

/// The line around a control that holds the keyboard, or none when it does not.
fn ring(focused: bool, colors: ThemeColors) -> Hsla {
    if focused {
        colors.focus
    } else {
        gpui::transparent_black()
    }
}

/// What the upgrade page tells the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpgradeEvent {
    /// The back link was clicked.
    Back,
    /// The number of seats or where paying stands changed.
    Changed(UpgradeState),
    /// `Continue to payment` was clicked.
    Continue(UpgradeState),
    /// `Register interest` was clicked.
    Register(UpgradeState),
    /// `Cancel` was clicked while waiting for payment.
    Cancel(UpgradeState),
}

/// The upgrade page: what Cloud costs and how many seats a business wants.
pub struct UpgradeView {
    state: UpgradeState,
    /// The room the page has, beside the sidebar or without it.
    room: Room,
    scroll: ScrollHandle,
    back: FocusHandle,
    less: FocusHandle,
    more: FocusHandle,
    pay: FocusHandle,
    cancel: FocusHandle,
}

impl EventEmitter<UpgradeEvent> for UpgradeView {}

impl UpgradeView {
    /// The page at `prices`, starting at the fewest seats.
    pub fn new(prices: Prices, cx: &mut Context<Self>) -> Self {
        Self {
            state: UpgradeState::new(prices),
            room: Room::new(),
            scroll: ScrollHandle::new(),
            back: cx.focus_handle().tab_stop(true),
            less: cx.focus_handle().tab_stop(true),
            more: cx.focus_handle().tab_stop(true),
            pay: cx.focus_handle().tab_stop(true),
            cancel: cx.focus_handle().tab_stop(true),
        }
    }

    /// Shows `state`.
    pub fn show(&mut self, state: UpgradeState, cx: &mut Context<Self>) {
        self.state = UpgradeState {
            seats: state.prices.clamp_seats(state.seats),
            ..state
        };
        cx.notify();
    }

    /// Changes the number of seats by `delta`, within what the prices allow. Another number
    /// than the registered one can be registered again.
    fn change_seats(&mut self, delta: i32, cx: &mut Context<Self>) {
        if self.state.payment.is_busy() {
            return;
        }
        let fewest = self.state.prices.fewest_seats() as i32;
        let next = (self.state.seats as i32 + delta).clamp(fewest, MAX_SEATS as i32) as u32;
        if next == self.state.seats {
            return;
        }
        self.state.seats = next;
        if self.state.payment == PaymentState::Registered {
            self.state.payment = PaymentState::Ready;
        }
        cx.emit(UpgradeEvent::Changed(self.state));
        cx.notify();
    }

    /// Goes on to payment for the seats chosen, or registers interest in them while Cloud
    /// can't be bought yet.
    fn go_on(&mut self, cx: &mut Context<Self>) {
        if self.state.payment.is_busy() || self.state.payment == PaymentState::Registered {
            return;
        }
        if self.state.prices.open {
            self.state.payment = PaymentState::Waiting;
            cx.emit(UpgradeEvent::Continue(self.state));
        } else {
            self.state.payment = PaymentState::Registering;
            cx.emit(UpgradeEvent::Register(self.state));
        }
        cx.notify();
    }

    /// Leaves waiting for payment and shows the page as it was.
    fn cancel_payment(&mut self, cx: &mut Context<Self>) {
        if self.state.payment != PaymentState::Waiting {
            return;
        }
        self.state.payment = PaymentState::Ready;
        cx.emit(UpgradeEvent::Cancel(self.state));
        cx.notify();
    }

    /// One of the two buttons around the number of seats.
    fn step_button(
        id: &'static str,
        icon: &'static [u8],
        handle: &FocusHandle,
        enabled: bool,
        focused: bool,
        less: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let color = if enabled { colors.ink } else { colors.off };
        let mut button = div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(28.0))
            .h(px(26.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(ring(focused && enabled, colors));
        if enabled {
            let delta = if less { -1 } else { 1 };
            button = button
                .track_focus(handle)
                .cursor_pointer()
                .hover(move |style| style.bg(colors.btn_over))
                .key_context("CloudSeats")
                .on_action(cx.listener(move |this, _: &FormActivate, _, cx| {
                    cx.stop_propagation();
                    this.change_seats(delta, cx);
                }))
                .on_action(cx.listener(|this, _: &MoveUp, _, cx| {
                    cx.stop_propagation();
                    this.change_seats(1, cx);
                }))
                .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
                    cx.stop_propagation();
                    this.change_seats(-1, cx);
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.change_seats(delta, cx)));
        }
        button.child(
            svg()
                .data(icon)
                .flex_none()
                .size(px(14.0))
                .text_color(color),
        )
    }
}

impl Render for UpgradeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let seats = self.state.seats;
        let fewest = self.state.prices.fewest_seats();
        let mut visible = vec![&self.back];
        if self.state.payment == PaymentState::Waiting {
            visible.push(&self.cancel);
        } else {
            let steps = !self.state.payment.is_busy();
            if steps && seats > fewest {
                visible.push(&self.less);
            }
            if steps && seats < MAX_SEATS {
                visible.push(&self.more);
            }
            visible.push(&self.pay);
        }
        let visible_focused = visible.iter().any(|handle| handle.is_focused(window));
        let own_focused = [&self.back, &self.less, &self.more, &self.pay, &self.cancel]
            .iter()
            .any(|handle| handle.is_focused(window));
        if own_focused && !visible_focused {
            let target = if self.state.payment == PaymentState::Waiting {
                self.cancel.clone()
            } else if self.state.payment.is_busy() {
                self.pay.clone()
            } else if self.less.is_focused(window) && seats < MAX_SEATS {
                self.more.clone()
            } else if self.more.is_focused(window) && seats > fewest {
                self.less.clone()
            } else {
                self.pay.clone()
            };
            window.focus(&target, cx);
        }
        let room = self.room.width(window);
        let narrow = room < 760.0;
        let side = if narrow { 16.0 } else { 26.0 };
        let table_width = if narrow {
            (room - side * 2.0).max(0.0)
        } else {
            (room - 52.0).clamp(0.0, 760.0)
        };
        let (label_w, second_w, third_w) = if narrow {
            let rest = (table_width - 84.0).max(0.0);
            (84.0, rest * 0.85 / 2.35, rest * 1.5 / 2.35)
        } else {
            let rest = (table_width - 96.0).max(0.0);
            (96.0, rest / 2.72, rest * 1.72 / 2.72)
        };
        let (pad_right, pad_left) = if narrow { (8.0, 10.0) } else { (14.0, 16.0) };
        let cell = |width: f32, min_h: f32, muted: bool, line: bool| -> Div {
            div()
                .flex()
                .flex_none()
                .items_center()
                .min_h(px(min_h))
                .w(px(width))
                .pr(px(pad_right))
                .min_w_0()
                .when(narrow, |this| this.py(px(6.0)))
                .when(line, |this| this.border_b_1().border_color(colors.line))
                .text_body()
                .text_color(if muted { colors.soft } else { colors.ink })
        };
        let heading = |name: &str, price: String, colors: ThemeColors| {
            div()
                .flex()
                .flex_col()
                .items_start()
                .justify_center()
                .child(
                    div()
                        .text_size(px(15.0))
                        .line_height(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.ink)
                        .child(name.to_string()),
                )
                .child(div().text_body().text_color(colors.soft).child(price))
        };
        let back = div()
            .id("upgrade-back-focus")
            .track_focus(&self.back)
            .m(px(-1.0))
            .rounded(px(sizes::CORNER_SMALL))
            .border_1()
            .border_color(ring(self.back.is_focused(window), colors))
            .key_context("CloudControl")
            .on_action(cx.listener(|_, _: &FormActivate, _, cx| {
                cx.stop_propagation();
                cx.emit(UpgradeEvent::Back);
            }))
            .cursor_pointer()
            .on_click(cx.listener(|_, _, _, cx| cx.emit(UpgradeEvent::Back)))
            .child(BackLink::new("upgrade-back-link", "Settings"));
        let head = div()
            .flex()
            .flex_col()
            .flex_none()
            .pt(px(14.0))
            .px(px(26.0))
            .pb(px(12.0))
            .child(back)
            .child(
                div()
                    .mt(px(6.0))
                    .text_title()
                    .text_color(colors.ink)
                    .child("Upgrade to Cloud"),
            );
        let prices = self.state.prices;
        let fewest = prices.fewest_seats();
        let steps_enabled = !self.state.payment.is_busy();
        let less_on = steps_enabled && self.state.seats > fewest;
        let more_on = steps_enabled && self.state.seats < MAX_SEATS;
        let mut rows = div().flex().flex_col().flex_none().child(
            div()
                .flex()
                .flex_none()
                .child(cell(label_w, 62.0, true, true))
                .child(
                    cell(second_w, 62.0, false, true)
                        .flex_col()
                        .items_start()
                        .justify_center()
                        .child(heading("Free", money(0), colors)),
                )
                .child(
                    cell(third_w, 62.0, false, true)
                        .flex_col()
                        .items_start()
                        .justify_center()
                        .pl(px(pad_left))
                        .child(heading(
                            "Cloud",
                            format!("{} a month", money(prices.base)),
                            colors,
                        )),
                ),
        );
        let info = [
            ("People", "Just you", "Your whole team"),
            ("Runs on", "This computer", "Its own server, day and night"),
            (
                "Backups",
                "You make your own",
                "Automatic every day, or at a time you pick",
            ),
            ("Export", "Already on your computer", "Everything, any time"),
        ];
        for (label, free, cloud) in info {
            rows = rows.child(
                div()
                    .flex()
                    .flex_none()
                    .child(cell(label_w, 38.0, true, true).child(label))
                    .child(cell(second_w, 38.0, false, true).child(free))
                    .child(
                        cell(third_w, 38.0, false, true)
                            .pl(px(pad_left))
                            .child(cloud),
                    ),
            );
        }
        let stepper = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(28.0))
            .rounded(px(sizes::CORNER_CONTROL))
            .border_1()
            .border_color(colors.edge)
            .bg(colors.btn)
            .child(Self::step_button(
                "upgrade-less",
                icons::MINUS,
                &self.less,
                less_on,
                self.less.is_focused(window),
                true,
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .min_w(px(26.0))
                    .text_strong()
                    .text_color(colors.ink)
                    .child(self.state.seats.to_string()),
            )
            .child(Self::step_button(
                "upgrade-more",
                icons::PLUS,
                &self.more,
                more_on,
                self.more.is_focused(window),
                false,
                cx,
            ));
        let seats_row = div()
            .flex()
            .flex_none()
            .child(cell(label_w, 46.0, true, true).child("Seats"))
            .child(cell(second_w, 46.0, false, true).child(prices.included.to_string()))
            .child(
                cell(third_w, 46.0, false, true).pl(px(pad_left)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .when(narrow, |this| this.flex_wrap().gap_y(px(6.0)))
                        .child(stepper)
                        .child(div().text_body().text_color(colors.soft).child(format!(
                            "{} included, {} for each extra",
                            prices.included,
                            money(prices.seat)
                        ))),
                ),
            );
        rows = rows.child(seats_row);
        let payment = self.state.payment;
        let pay_button = if payment == PaymentState::Waiting {
            div()
                .flex_none()
                .child(Button::new("upgrade-pay", "Waiting for payment").working(true))
        } else {
            let registered = payment == PaymentState::Registered;
            div().flex_none().child(
                div()
                    .id("upgrade-pay-focus")
                    .track_focus(&self.pay)
                    .m(px(-1.0))
                    .rounded(px(sizes::CORNER_CONTROL))
                    .border_1()
                    .border_color(ring(self.pay.is_focused(window) && !registered, colors))
                    .key_context("CloudControl")
                    .on_action(cx.listener(|this, _: &FormActivate, _, cx| {
                        cx.stop_propagation();
                        this.go_on(cx);
                    }))
                    .on_click(cx.listener(|this, _, _, cx| this.go_on(cx)))
                    .child(if registered {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .h(px(sizes::CONTROL_HEIGHT))
                            .text_strong()
                            .text_color(colors.ink)
                            .child(Mark::new(MarkKind::Check))
                            .child("Registered")
                            .into_any_element()
                    } else {
                        let registering = payment == PaymentState::Registering;
                        let label = if prices.open {
                            "Continue to payment"
                        } else if registering {
                            "Registering"
                        } else {
                            "Register interest"
                        };
                        Button::new("upgrade-pay", label)
                            .working(registering)
                            .into_any_element()
                    }),
            )
        };
        let total_row = div()
            .flex()
            .flex_none()
            .child(cell(label_w, 58.0, true, false).child("Each month"))
            .child(cell(second_w, 58.0, false, false).child(money(0)))
            .child(
                cell(third_w, 58.0, false, false).pl(px(pad_left)).child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .when(narrow, |this| this.flex_wrap().gap_y(px(6.0)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_title()
                                .text_color(colors.ink)
                                .child(money(prices.total(self.state.seats))),
                        )
                        .child(pay_button),
                ),
            );
        rows = rows.child(total_row);
        let mut go = cell(third_w, 0.0, false, false)
            .pl(px(pad_left))
            .items_start()
            .gap(px(10.0))
            .pb(px(16.0));
        let (words, words_color) = match payment {
            PaymentState::Waiting => (
                "Finish paying in your browser, then come back to this window.",
                colors.soft,
            ),
            PaymentState::Unreachable => (
                "Blank could not open the payment page. Check your internet connection and try again.",
                colors.bad,
            ),
            PaymentState::NotRegistered => (
                "Blank could not register your interest. Check your internet connection and try again.",
                colors.bad,
            ),
            PaymentState::Registered => {
                ("Thank you. We'll email you when Cloud opens.", colors.soft)
            }
            PaymentState::Ready if prices.open => ("Cancel any time. No refunds.", colors.soft),
            PaymentState::Ready | PaymentState::Registering => (
                "Cloud is coming soon. We'll email you when it opens. Registering sends us your name, email address and seats.",
                colors.soft,
            ),
        };
        go = go.child(
            div()
                .flex_1()
                .min_w_0()
                .text_body()
                .text_color(words_color)
                .child(words),
        );
        if payment == PaymentState::Waiting {
            go = go.child(
                div()
                    .id("upgrade-cancel-focus")
                    .track_focus(&self.cancel)
                    .m(px(-1.0))
                    .rounded(px(sizes::CORNER_CONTROL))
                    .border_1()
                    .border_color(ring(self.cancel.is_focused(window), colors))
                    .key_context("CloudControl")
                    .on_action(cx.listener(|this, _: &FormActivate, _, cx| {
                        cx.stop_propagation();
                        this.cancel_payment(cx);
                    }))
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_payment(cx)))
                    .child(Button::new("upgrade-cancel", "Cancel").quiet()),
            );
        }
        rows = rows.child(
            div()
                .flex()
                .flex_none()
                .child(div().flex_none().w(px(label_w)))
                .child(div().flex_none().w(px(second_w)))
                .child(go),
        );
        let table = div()
            .relative()
            .flex()
            .flex_col()
            .mt(px(2.0))
            .mb(px(18.0))
            .ml(px(side))
            .w(px(table_width))
            .child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .right(px(0.0))
                    .w(px(third_w))
                    .rounded(px(sizes::CORNER_CONTAINER))
                    .bg(colors.band),
            )
            .child(rows);
        let body = div()
            .id("upgrade-body")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(table);
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(self.room.probe(cx.entity().downgrade()))
            .child(head)
            .child(body)
    }
}
