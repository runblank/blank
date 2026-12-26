//! The upgrade page for moving a business to Cloud.

use blank_theme::ActiveTheme;
use blank_ui::{BackLink, TextStyles};
use gpui::{Context, EventEmitter, IntoElement, Render, ScrollHandle, Window, div, prelude::*, px};

use crate::plan::{Prices, UpgradeState};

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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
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
        let body = div()
            .id("upgrade-body")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        let _ = self.state.seats;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(head)
            .child(body)
    }
}
