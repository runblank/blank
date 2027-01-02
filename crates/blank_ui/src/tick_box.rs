use std::time::Instant;

use blank_theme::ActiveTheme;
use gpui::{
    App, BoxShadow, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, IntoElement,
    KeyBinding, NoAction, Render, SharedString, Transformation, Window, actions, div, prelude::*,
    px, size, svg,
};

use crate::{TextStyles, icons, motion};

actions!(tick_box, [TickBoxToggle]);

/// Events emitted by a [`TickBox`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickBoxEvent {
    /// A person flipped the box. Carries the new state.
    Changed(bool),
}

/// A yes/no value with an optional label to its right. A GPUI entity: create it with
/// `cx.new(|cx| TickBox::new(cx))`.
pub struct TickBox {
    focus_handle: FocusHandle,
    ticked: bool,
    label: Option<SharedString>,
    disabled: bool,
    /// How much of the tick is shown, where it is heading, and since when.
    tick_from: f32,
    tick_to: f32,
    tick_started: Instant,
}

impl TickBox {
    /// Creates an unticked, enabled box with no label.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            ticked: false,
            label: None,
            disabled: false,
            tick_from: 0.0,
            tick_to: 0.0,
            tick_started: Instant::now(),
        }
    }

    /// Builder: the words shown to the right of the box.
    pub fn with_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Builder: whether the box starts ticked.
    pub fn with_ticked(mut self, ticked: bool) -> Self {
        self.ticked = ticked;
        self.tick_from = if ticked { 1.0 } else { 0.0 };
        self.tick_to = self.tick_from;
        self
    }

    /// Builder: whether the box is disabled.
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.update_tab_stop();
        self
    }

    /// Whether the box is ticked right now.
    pub fn is_ticked(&self) -> bool {
        self.ticked
    }

    /// Shows a new state without telling anyone it was flipped.
    pub fn set_ticked(&mut self, ticked: bool, cx: &mut Context<Self>) {
        self.ticked = ticked;
        self.tick_from = if ticked { 1.0 } else { 0.0 };
        self.tick_to = self.tick_from;
        self.tick_started = Instant::now();
        cx.notify();
    }

    /// Enables or disables the box. A disabled box is not a tab stop.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.disabled = disabled;
        self.update_tab_stop();
        cx.notify();
    }

    /// Keeps the focus handle out of the tab order while the box is disabled.
    fn update_tab_stop(&mut self) {
        self.focus_handle = self.focus_handle.clone().tab_stop(!self.disabled);
    }

    /// The share of the tick shown at `now`.
    fn tick_size(&self, now: Instant) -> f32 {
        if self.tick_from == self.tick_to {
            return self.tick_to;
        }
        let elapsed = now.saturating_duration_since(self.tick_started);
        if elapsed >= motion::QUICK {
            return self.tick_to;
        }
        let share = motion::ease(elapsed.as_secs_f32() / motion::QUICK.as_secs_f32());
        self.tick_from + (self.tick_to - self.tick_from) * share
    }

    /// Flips the state and tells the caller. A click lets the tick ease to its
    /// new state; every other flip shows it at its new state at once.
    fn flip(&mut self, eases: bool, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let shown = self.tick_size(now);
        self.ticked = !self.ticked;
        let target = if self.ticked { 1.0 } else { 0.0 };
        if eases && !cx.reduce_motion() {
            self.tick_from = shown;
            self.tick_to = target;
            self.tick_started = now;
        } else {
            self.tick_from = target;
            self.tick_to = target;
            self.tick_started = now;
        }
        cx.emit(TickBoxEvent::Changed(self.ticked));
        cx.notify();
    }

    /// Takes a click on the box or its label.
    fn clicked(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        self.focus_handle.focus(window, cx);
        self.flip(true, cx);
    }

    /// Flips the box from Space or Enter while it holds the keyboard.
    fn toggle(&mut self, _: &TickBoxToggle, _window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            cx.propagate();
            return;
        }
        self.flip(false, cx);
    }
}

impl Render for TickBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let enabled = !self.disabled;
        let focused = enabled && self.focus_handle.is_focused(window);

        let border = if self.disabled {
            colors.off_line
        } else if focused {
            colors.focus
        } else if self.ticked {
            colors.main
        } else {
            colors.mark
        };
        let fill = if self.disabled {
            if self.ticked {
                colors.off_fill
            } else {
                colors.field
            }
        } else if self.ticked {
            colors.main
        } else {
            colors.field
        };
        let check_color = if self.disabled {
            colors.off_ink
        } else {
            colors.on_main
        };

        let mut mark = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(15.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(border)
            .bg(fill);
        if focused {
            mark = mark.shadow(vec![
                BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
            ]);
        }
        let now = cx.background_executor().now();
        let tick = self.tick_size(now);
        if self.tick_from != self.tick_to
            && now.saturating_duration_since(self.tick_started) < motion::QUICK
        {
            window.request_animation_frame();
        }
        if tick > 0.0 {
            let mut check = svg()
                .data(icons::CHECK)
                .flex_none()
                .size(px(15.0))
                .text_color(check_color);
            if tick < 1.0 {
                let scale = 0.8 + 0.2 * tick;
                check = check.with_transformation(
                    Transformation::scale(size(scale, scale)).with_alpha(tick),
                );
            }
            mark = mark.child(check);
        }

        let label_color = if self.disabled {
            colors.off
        } else {
            colors.ink
        };
        let mut root = div()
            .id(("tick-box", cx.entity_id()))
            .flex()
            .items_center()
            .gap(px(9.0))
            .min_h(px(24.0))
            .key_context("TickBox")
            .when(enabled, |this| this.track_focus(&self.focus_handle))
            .on_action(cx.listener(Self::toggle))
            .child(mark);
        if let Some(label) = &self.label {
            root = root.child(
                div()
                    .text_body()
                    .text_color(label_color)
                    .child(label.clone()),
            );
        }
        if enabled {
            root = root.cursor_pointer().on_click(cx.listener(Self::clicked));
        }
        root
    }
}

impl Focusable for TickBox {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<TickBoxEvent> for TickBox {}

/// Registers the key bindings of the choice controls, in their key contexts. Call once at
/// start-up.
pub fn bind_control_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("space", TickBoxToggle, Some("TickBox")),
        KeyBinding::new("enter", TickBoxToggle, Some("TickBox")),
        // Enter presses the button that has the keyboard, whatever it does elsewhere.
        KeyBinding::new("enter", NoAction, Some("Button")),
        KeyBinding::new("up", crate::pick_list::PickListMoveUp, Some("PickList")),
        KeyBinding::new("down", crate::pick_list::PickListMoveDown, Some("PickList")),
        KeyBinding::new(
            "home",
            crate::pick_list::PickListMoveToFirst,
            Some("PickList"),
        ),
        KeyBinding::new(
            "end",
            crate::pick_list::PickListMoveToLast,
            Some("PickList"),
        ),
        KeyBinding::new("enter", crate::pick_list::PickListEnter, Some("PickList")),
        KeyBinding::new(
            "space",
            crate::pick_list::PickListSpace,
            Some("PickList && closed"),
        ),
        KeyBinding::new("escape", crate::pick_list::PickListEscape, Some("PickList")),
    ]);
}
