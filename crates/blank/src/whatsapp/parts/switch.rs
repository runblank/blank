//! A switch that turns one thing on or off.

use blank_theme::ActiveTheme;
use gpui::{
    BoxShadow, Context, EventEmitter, FocusHandle, IntoElement, KeyDownEvent, Render, Window, div,
    prelude::*, px,
};

/// How much is left of the colors of a switch that can't be turned.
const FAINT: f32 = 0.55;

/// A person turned the switch.
pub struct Switched;

/// The switch at the right of what it turns on.
pub struct Switch {
    on: bool,
    /// Nobody can turn it now.
    disabled: bool,
    focus: FocusHandle,
}

impl EventEmitter<Switched> for Switch {}

impl Switch {
    pub fn new(on: bool, cx: &mut Context<Self>) -> Self {
        Self {
            on,
            disabled: false,
            focus: cx.focus_handle().tab_stop(true),
        }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    /// Shows how the thing stands now. Nobody is told.
    pub fn show(&mut self, on: bool, disabled: bool, cx: &mut Context<Self>) {
        if (self.on, self.disabled) != (on, disabled) {
            (self.on, self.disabled) = (on, disabled);
            cx.notify();
        }
    }

    /// Turns it without telling the owner.
    pub fn set_on(&mut self, on: bool, cx: &mut Context<Self>) {
        self.show(on, self.disabled, cx);
    }

    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.show(self.on, disabled, cx);
    }

    fn turn(&mut self, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        self.on = !self.on;
        cx.emit(Switched);
        cx.notify();
    }
}

impl Render for Switch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let (mut track, mut knob) = (colors.slot, colors.knob);
        if self.on {
            track = colors.main;
        }
        if self.disabled {
            track = track.opacity(FAINT);
            // It lies on the page's color, so that the track doesn't shine through it.
            knob = colors.bg.blend(knob.opacity(FAINT));
        }
        div()
            .id("switch")
            .track_focus(&self.focus)
            .flex()
            .flex_none()
            .items_center()
            .when(self.on, |this| this.justify_end())
            .h(px(19.0))
            .w(px(32.0))
            .px(px(2.0))
            .rounded_full()
            .when(!self.disabled, |this| this.cursor_pointer())
            .bg(track)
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
            .child(div().flex_none().size(px(15.0)).rounded_full().bg(knob))
    }
}
