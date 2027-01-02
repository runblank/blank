use std::time::Instant;

use blank_theme::ActiveTheme;
use gpui::{
    App, BorderStyle, Bounds, Corners, Edges, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, LayoutId, Pixels, RenderOnce, SharedString, Window, div,
    prelude::*, px, quad, size, transparent_black,
};

use crate::TextStyles;
use crate::charts::{FigureFormat, format_figure_with};
use crate::motion::{self, QUICK};
use crate::sizes::CORNER_MARK;

/// A filled bar that moves smoothly to a new fraction and drops at once when it
/// shrinks, so it never runs backwards slowly.
struct FillView {
    id: ElementId,
    fraction: f32,
    color: Hsla,
    radius: Pixels,
}

struct FillState {
    from: f32,
    to: f32,
    start: Instant,
}

impl FillState {
    fn shown(&self, now: Instant) -> f32 {
        if self.from == self.to {
            return self.to;
        }
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= QUICK {
            return self.to;
        }
        let share = motion::ease(elapsed.as_secs_f32() / QUICK.as_secs_f32());
        self.from + (self.to - self.from) * share
    }
}

impl Element for FillView {
    type RequestLayoutState = (gpui::AnyElement, f32);
    type PrepaintState = f32;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let global_id = global_id.expect("a fill always has an id");
        let now = cx.background_executor().now();
        let reduce = cx.reduce_motion();
        let shown = window.with_element_state::<FillState, _>(global_id, |state, window| {
            let mut state = state.unwrap_or(FillState {
                from: self.fraction,
                to: self.fraction,
                start: now,
            });
            let shown = state.shown(now);
            if reduce || self.fraction < shown {
                state.from = self.fraction;
                state.to = self.fraction;
                state.start = now;
            } else if self.fraction != state.to {
                state.from = shown;
                state.to = self.fraction;
                state.start = now;
            }
            if state.from != state.to && now.saturating_duration_since(state.start) < QUICK {
                window.request_animation_frame();
            }
            (state.shown(now), state)
        });
        let mut child = div().size_full().into_any_element();
        let layout_id = child.request_layout(window, cx);
        (layout_id, (child, shown))
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> f32 {
        let _ = request_layout.0.prepaint(window, cx);
        request_layout.1
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        shown: &mut f32,
        window: &mut Window,
        cx: &mut App,
    ) {
        let width = bounds.size.width * *shown;
        if *shown > 0.0 && width > px(0.0) {
            let filled = Bounds::new(bounds.origin, size(width, bounds.size.height));
            window.paint_quad(quad(
                filled,
                Corners::all(self.radius),
                self.color,
                Edges::<Pixels>::default(),
                transparent_black(),
                BorderStyle::default(),
            ));
        }
        request_layout.0.paint(window, cx);
    }
}

/// A bare progress line: a 3 px track with rounded ends and its filled part.
#[derive(IntoElement)]
pub struct ProgressLine {
    fraction: f32,
    id: ElementId,
    on_line: bool,
}

impl ProgressLine {
    /// Creates a line filled to `fraction`, from 0 to 1.
    pub fn new(fraction: f32) -> Self {
        Self {
            fraction,
            id: ElementId::from("progress-line"),
            on_line: false,
        }
    }

    /// Draws the track as strong as the line under a row, for a bar that stands on one.
    pub fn on_line(mut self) -> Self {
        self.on_line = true;
        self
    }

    /// Gives the line an id of its own when several share a screen.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
}

impl RenderOnce for ProgressLine {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let fraction = if self.fraction.is_finite() {
            self.fraction.clamp(0.0, 1.0)
        } else {
            0.0
        };
        div()
            .w_full()
            .h(px(3.0))
            .rounded(px(2.0))
            .bg(if self.on_line {
                colors.line
            } else {
                colors.bone
            })
            .overflow_hidden()
            .child(FillView {
                id: self.id,
                fraction,
                color: colors.main,
                radius: px(2.0),
            })
    }
}

/// How far something is: done of a total.
#[derive(IntoElement)]
pub struct ProgressBar {
    id: Option<ElementId>,
    label: SharedString,
    done: f64,
    of: f64,
    unit: Option<SharedString>,
    note: Option<SharedString>,
}

impl ProgressBar {
    /// Creates a bar for a label and its two figures.
    pub fn new(label: impl Into<SharedString>, done: f64, of: f64) -> Self {
        Self {
            id: None,
            label: label.into(),
            done,
            of,
            unit: None,
            note: None,
        }
    }

    /// Gives the bar an id of its own when its label can change or repeat.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Adds the unit the two figures are counted in, such as `MB`.
    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = Some(unit.into());
        self
    }

    /// Adds a quiet note under the track.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }
}

/// Writes a non-negative figure with digit grouping, with one decimal when it is not whole.
fn figure_text(value: f64) -> String {
    let decimals = if value.fract() == 0.0 { 0 } else { 1 };
    format_figure_with(value, &FigureFormat::new(), decimals)
}

impl RenderOnce for ProgressBar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let ProgressBar {
            id,
            label,
            done,
            of,
            unit,
            note,
        } = self;
        let done = if done.is_finite() { done.max(0.0) } else { 0.0 };
        let of = if of.is_finite() { of.max(0.0) } else { 0.0 };
        let shown_done = if of == 0.0 { 0.0 } else { done };
        let fraction = if of > 0.0 {
            (done / of).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let label_key = label.clone();
        let words = match unit {
            // A size that is not known yet says nothing rather than "0 of 0".
            Some(_) if of == 0.0 => String::new(),
            Some(unit) => format!("{} of {} {unit}", figure_text(shown_done), figure_text(of)),
            None => format!("{} of {}", figure_text(shown_done), figure_text(of)),
        };

        let mut root = div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .min_w_0()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_body()
                            .text_color(colors.ink)
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .text_meta()
                            .text_color(colors.soft)
                            .child(words),
                    ),
            )
            .child(
                div()
                    .mt(px(8.0))
                    .w_full()
                    .h(px(6.0))
                    .rounded(px(CORNER_MARK))
                    .bg(colors.line)
                    .overflow_hidden()
                    .child(FillView {
                        id: id.unwrap_or_else(|| {
                            ElementId::from((ElementId::from(label_key), "progress-fill"))
                        }),
                        fraction: fraction as f32,
                        color: colors.now,
                        radius: px(CORNER_MARK),
                    }),
            );

        if let Some(note) = note {
            root = root.child(
                div()
                    .mt(px(4.0))
                    .min_w_0()
                    .truncate()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(note),
            );
        }
        root
    }
}
