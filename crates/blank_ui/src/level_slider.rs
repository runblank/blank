use blank_theme::ActiveTheme;
use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, SharedString, Window, div,
    linear_color_stop, linear_gradient, prelude::*, px, relative,
};

use crate::sizes::CORNER_CONTROL;
use crate::{PickChoice, TextStyles};

/// Height of the bar, which is also how wide its round handle is.
const BAR: f32 = 20.0;

/// Width of the dot that marks a level.
const DOT: f32 = 4.0;

/// Events emitted by a [`LevelSlider`].
#[derive(Clone, PartialEq, Eq)]
pub enum LevelSliderEvent {
    /// A person settled on a level. Carries its key.
    Picked(SharedString),
}

/// A bar with one stop for each level, lowest at the left, filled up to the chosen one in a
/// colour that grows stronger with the level. Empty when no level is chosen.
pub struct LevelSlider {
    focus_handle: FocusHandle,
    levels: Vec<PickChoice>,
    chosen: Option<SharedString>,
    /// The level under the handle while it is being dragged.
    dragged: Option<usize>,
}

impl LevelSlider {
    /// Creates a slider with no levels and nothing chosen.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            levels: Vec::new(),
            chosen: None,
            dragged: None,
        }
    }

    /// Gives the slider new levels, lowest first.
    pub fn set_levels(&mut self, levels: Vec<PickChoice>, cx: &mut Context<Self>) {
        if self.levels != levels {
            self.levels = levels;
            self.dragged = None;
            cx.notify();
        }
    }

    /// Shows a new chosen level without telling anyone it was picked.
    pub fn set_chosen(&mut self, chosen: Option<SharedString>, cx: &mut Context<Self>) {
        if self.chosen != chosen {
            self.chosen = chosen;
            cx.notify();
        }
    }

    /// The level the handle stands on.
    fn at(&self) -> Option<usize> {
        self.dragged.or_else(|| {
            let chosen = self.chosen.as_ref()?;
            self.levels.iter().position(|level| &level.key == chosen)
        })
    }

    /// Chooses the level at `index` and tells the caller.
    fn pick(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(level) = self.levels.get(index) else {
            return;
        };
        let key = level.key.clone();
        self.chosen = Some(key.clone());
        cx.emit(LevelSliderEvent::Picked(key));
        cx.notify();
    }

    /// Lets go of the handle where it stands.
    fn let_go(&mut self, _: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.dragged.take() {
            self.pick(index, cx);
        }
    }

    /// Left and right move the handle one level while the slider holds the keyboard.
    fn key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = &event.keystroke.modifiers;
        if modifiers.platform || modifiers.control || modifiers.alt || self.levels.is_empty() {
            return;
        }
        let at = self.at();
        let last = self.levels.len() - 1;
        let next = match event.keystroke.key.as_str() {
            "left" => at.map_or(0, |at| at.saturating_sub(1)),
            "right" => at.map_or(0, |at| (at + 1).min(last)),
            _ => return,
        };
        if at != Some(next) {
            self.pick(next, cx);
        }
        cx.stop_propagation();
    }
}

impl Render for LevelSlider {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let entity = cx.entity_id();
        let focused = self.focus_handle.is_focused(window) && window.last_input_was_keyboard();
        let at = self.at();
        let count = self.levels.len();
        let radius = px(BAR / 2.0);

        let levels = self.levels.iter().enumerate().map(|(index, level)| {
            let here = at == Some(index);
            let reached = at.is_some_and(|at| index <= at);
            let shade = |stop: f32| {
                let strength = 0.3 + 0.7 * (index as f32 + stop) / count as f32;
                linear_color_stop(colors.main.opacity(strength), stop)
            };
            let handle = div()
                .flex_none()
                .size(px(BAR))
                .rounded_full()
                .bg(colors.on_main)
                .border_2()
                .border_color(colors.main);
            let dot = div()
                .flex_none()
                .size(px(DOT))
                .rounded_full()
                .bg(if reached { colors.on_main } else { colors.mark });
            let bar = div()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .w_full()
                .h(px(BAR))
                .bg(colors.fill)
                .when(index == 0, |this| this.rounded_l(radius))
                .when(index + 1 == count, |this| this.rounded_r(radius))
                .when(reached, |this| {
                    this.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .h_full()
                            .w(relative(if here { 0.5 } else { 1.0 }))
                            .bg(linear_gradient(90.0, shade(0.0), shade(1.0)))
                            .when(index == 0, |this| this.rounded_l(radius)),
                    )
                })
                .child(div().relative().child(if here { handle } else { dot }));
            div()
                .id(("level", index))
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(6.0))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                        this.focus_handle.focus(window, cx);
                        this.dragged = Some(index);
                        cx.notify();
                    }),
                )
                .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                    if this.dragged.is_some_and(|dragged| dragged != index) {
                        this.dragged = Some(index);
                        cx.notify();
                    }
                }))
                .child(bar)
                .child(
                    div()
                        .text_meta()
                        .whitespace_nowrap()
                        .text_color(if here { colors.ink } else { colors.soft })
                        .child(level.label.clone()),
                )
        });

        div()
            .id(("level-slider", entity))
            .relative()
            .flex()
            .w_full()
            .key_context("LevelSlider")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::let_go))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::let_go))
            .children(levels)
            .when(focused, |this| {
                this.child(
                    div()
                        .absolute()
                        .top(px(-4.0))
                        .left(px(-4.0))
                        .right(px(-4.0))
                        .bottom(px(-4.0))
                        .rounded(px(CORNER_CONTROL + 4.0))
                        .border_2()
                        .border_color(colors.focus),
                )
            })
    }
}

impl Focusable for LevelSlider {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<LevelSliderEvent> for LevelSlider {}
