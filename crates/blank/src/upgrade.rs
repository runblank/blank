//! The upgrade page for moving a business to Cloud.

use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::{BackLink, TextStyles, sizes};
use gpui::{
    Context, Div, EventEmitter, FontWeight, IntoElement, Render, ScrollHandle, Window, div,
    prelude::*, px,
};

use crate::plan::{Prices, UpgradeState, money};

/// What the upgrade page tells the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpgradeEvent {
    /// The back link was clicked.
    Back,
    /// The number of seats or where paying stands changed.
    Changed(UpgradeState),
    /// `Continue to payment` was clicked.
    Continue(UpgradeState),
    /// `Cancel` was clicked while waiting for payment.
    Cancel(UpgradeState),
}

/// The upgrade page: what Cloud costs and how many seats a business wants.
pub struct UpgradeView {
    state: UpgradeState,
    scroll: ScrollHandle,
}

impl EventEmitter<UpgradeEvent> for UpgradeView {}

impl UpgradeView {
    /// The page at `prices`, starting at the fewest seats.
    pub fn new(prices: Prices, _cx: &mut Context<Self>) -> Self {
        Self {
            state: UpgradeState::new(prices),
            scroll: ScrollHandle::new(),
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
}

impl Render for UpgradeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let viewport = f32::from(window.viewport_size().width);
        let narrow = viewport < 760.0;
        let side = if narrow { 16.0 } else { 26.0 };
        let table_width = if narrow {
            (viewport - side * 2.0).max(0.0)
        } else {
            (viewport - 52.0).clamp(0.0, 760.0)
        };
        let (label_w, second_w, third_w) = if narrow {
            let rest = (table_width - 60.0).max(0.0);
            (60.0, rest * 0.85 / 2.35, rest * 1.5 / 2.35)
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
            .id("upgrade-back")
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
        let mut rows = div()
            .flex()
            .flex_none()
            .child(cell(label_w, 62.0, true, true))
            .child(
                cell(second_w, 62.0, false, true)
                    .flex_col()
                    .items_start()
                    .child(heading("Free", money(0), colors)),
            )
            .child(
                cell(third_w, 62.0, false, true)
                    .flex_col()
                    .items_start()
                    .pl(px(pad_left))
                    .child(heading(
                        "Cloud",
                        format!("{} a month", money(prices.base)),
                        colors,
                    )),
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
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(head)
            .child(body)
    }
}
