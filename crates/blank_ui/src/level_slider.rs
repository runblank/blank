use std::cell::RefCell;
use std::rc::Rc;

use blank_theme::ActiveTheme;
use gpui::{
    App, BorderStyle, Bounds, Context, Corners, Edges, Element, ElementId, EventEmitter,
    FocusHandle, Focusable, GlobalElementId, Hsla, InspectorElementId, IntoElement, KeyDownEvent,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render,
    SharedString, Window, canvas, div, linear_color_stop, linear_gradient, point, prelude::*, px,
    quad, relative, size,
};

use crate::motion::GlideValue;
use crate::sizes::CORNER_CONTROL;
use crate::{PickChoice, TextStyles};

/// Where the knob stands, which level it belongs to, and the window it was placed for.
struct KnobState {
    x: GlideValue,
    level: Option<usize>,
    dragging: bool,
    viewport_width: f32,
    viewport_height: f32,
}

/// Paints the knob over the bars, gliding to a clicked level and following the
/// pointer while dragged.
struct ChoiceKnob<E> {
    id: ElementId,
    child: Option<E>,
    at: Option<usize>,
    drag_x: Option<f32>,
    snap_change: bool,
    color: Hsla,
    border: Hsla,
    geometry: Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>,
}

impl<E: IntoElement + 'static> Element for ChoiceKnob<E> {
    type RequestLayoutState = Option<gpui::AnyElement>;
    type PrepaintState = (Option<gpui::AnyElement>, Option<Bounds<Pixels>>);

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut child = self
            .child
            .take()
            .expect("a knob layer is laid out once")
            .into_any_element();
        let layout_id = child.request_layout(window, cx);
        (layout_id, Some(child))
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let global_id = global_id.expect("a knob layer always has an id");
        let mut child = child.take().expect("a knob layer is laid out once");
        let _ = child.prepaint(window, cx);
        let now = cx.background_executor().now();
        let reduce = cx.reduce_motion();
        let viewport = window.viewport_size();
        let viewport_width = viewport.width.as_f32();
        let viewport_height = viewport.height.as_f32();
        let geometry = self.geometry.borrow();
        let bar_at = |index: usize| geometry.get(index).copied().flatten();
        let marker = window.with_element_state::<KnobState, _>(global_id, |state, window| {
            let fresh = state.is_none();
            let mut state = state.unwrap_or_else(|| KnobState {
                x: GlideValue::new(0.0),
                level: None,
                dragging: false,
                viewport_width,
                viewport_height,
            });
            let resized =
                state.viewport_width != viewport_width || state.viewport_height != viewport_height;
            state.viewport_width = viewport_width;
            state.viewport_height = viewport_height;
            let bar = self.at.and_then(bar_at);
            let dragging = self.drag_x.is_some();
            let changed = state.level != self.at || state.dragging != dragging;
            let snap = fresh
                || resized
                || reduce
                || (changed && self.snap_change)
                || (changed && !state.dragging && dragging);
            let mut moving = false;
            let marker = match bar {
                Some(place) => {
                    let center_x = f32::from(place.left()) + f32::from(place.size.width) * 0.5;
                    let center_y = f32::from(place.top()) + f32::from(place.size.height) * 0.5;
                    let target_x = match self.drag_x {
                        Some(pointer_x) => {
                            pointer_x.clamp(f32::from(bounds.left()), f32::from(bounds.right()))
                        }
                        None => center_x,
                    };
                    if snap || fresh || dragging {
                        state.x.snap(target_x, now);
                    } else if state.x.value() != target_x || state.x.moving() {
                        moving |= state.x.set(target_x, now, reduce);
                    }
                    state.level = self.at;
                    state.dragging = dragging;
                    if moving {
                        window.request_animation_frame();
                    }
                    Some(Bounds::new(
                        point(px(state.x.value() - BAR * 0.5), px(center_y - BAR * 0.5)),
                        size(px(BAR), px(BAR)),
                    ))
                }
                None => {
                    state.x.snap(0.0, now);
                    state.level = None;
                    state.dragging = false;
                    None
                }
            };
            (marker, state)
        });
        (Some(child), marker)
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _child: &mut Self::RequestLayoutState,
        (child_element, marker): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(element) = child_element.as_mut() {
            element.paint(window, cx);
        }
        if let Some(marker) = marker {
            window.paint_quad(quad(
                *marker,
                Corners::all(px(BAR * 0.5)),
                self.color,
                Edges::all(px(2.0)),
                self.border,
                BorderStyle::default(),
            ));
        }
    }
}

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
    /// Where the pointer is across the slider while the handle is dragged.
    drag_x: Option<f32>,
    /// Whether the next change of level should glide rather than snap.
    animate_choice: bool,
}

impl LevelSlider {
    /// Creates a slider with no levels and nothing chosen.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            levels: Vec::new(),
            chosen: None,
            dragged: None,
            drag_x: None,
            animate_choice: false,
        }
    }

    /// Gives the slider new levels, lowest first.
    pub fn set_levels(&mut self, levels: Vec<PickChoice>, cx: &mut Context<Self>) {
        if self.levels != levels {
            self.levels = levels;
            self.dragged = None;
            self.drag_x = None;
            self.animate_choice = false;
            cx.notify();
        }
    }

    /// Shows a new chosen level without telling anyone it was picked.
    pub fn set_chosen(&mut self, chosen: Option<SharedString>, cx: &mut Context<Self>) {
        if self.chosen != chosen {
            self.chosen = chosen;
            self.animate_choice = false;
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
        self.drag_x = None;
        if let Some(index) = self.dragged.take() {
            self.animate_choice = true;
            cx.notify();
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
            self.animate_choice = false;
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
        let animate = std::mem::take(&mut self.animate_choice);
        let drag_x = self.drag_x;
        let geometry: Rc<RefCell<Vec<Option<Bounds<Pixels>>>>> =
            Rc::new(RefCell::new(vec![None; count]));

        let levels = self.levels.iter().enumerate().map(|(index, level)| {
            let here = at == Some(index);
            let reached = at.is_some_and(|at| index <= at);
            let shade = |stop: f32| {
                let strength = 0.3 + 0.7 * (index as f32 + stop) / count as f32;
                linear_color_stop(colors.main.opacity(strength), stop)
            };
            let bars = geometry.clone();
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
                .when(!here, |this| this.child(dot))
                .child(
                    canvas(
                        move |bounds, _, _| {
                            bars.borrow_mut()[index] = Some(bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                );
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
                        this.drag_x = None;
                        this.animate_choice = true;
                        cx.notify();
                    }),
                )
                .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                    if this.dragged.is_some() {
                        let x = f32::from(event.position.x);
                        if this.dragged != Some(index) || this.drag_x != Some(x) {
                            this.dragged = Some(index);
                            this.drag_x = Some(x);
                            cx.notify();
                        }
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
            .child(ChoiceKnob {
                id: ElementId::from(("level-knob", entity)),
                child: Some(div().flex().w_full().children(levels)),
                at,
                drag_x,
                snap_change: !animate,
                color: colors.on_main,
                border: colors.main,
                geometry,
            })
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
