//! A switch that turns one thing on or off.

use blank_theme::ActiveTheme;
use gpui::{
    BoxShadow, Context, EventEmitter, FocusHandle, IntoElement, KeyDownEvent, Render, Window, div,
    prelude::*, px,
};

/// A person turned the switch.
pub struct Switched;

/// The switch at the right of what it turns on.
pub struct Switch {
    on: bool,
    focus: FocusHandle,
}

impl EventEmitter<Switched> for Switch {}

impl Switch {
    pub fn new(on: bool, cx: &mut Context<Self>) -> Self {
        Self {
            on,
            focus: cx.focus_handle().tab_stop(true),
        }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    fn turn(&mut self, cx: &mut Context<Self>) {
        self.on = !self.on;
        cx.emit(Switched);
        cx.notify();
    }
}

impl Render for Switch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let knob = div().flex_none().size(px(14.0)).rounded_full();
        div()
            .id("switch")
            .track_focus(&self.focus)
            .flex()
            .flex_none()
            .items_center()
            .when(self.on, |this| this.justify_end())
            .h(px(18.0))
            .w(px(32.0))
            .px(px(2.0))
            .rounded_full()
            .cursor_pointer()
            .bg(if self.on { colors.main } else { colors.slot })
            .when(self.focus.is_focused(window), |this| {
                this.shadow(vec![
                    BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
                ])
            })
            .on_click(cx.listener(|this, _, _, cx| this.turn(cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "space" | "enter") {
                    this.turn(cx);
                    cx.stop_propagation();
                }
            }))
            .child(knob.bg(colors.knob))
    }
}
