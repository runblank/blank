use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use blank_theme::ActiveTheme;
use gpui::{
    Animation, AnimationExt, AnyElement, App, BorderStyle, Bounds, ClickEvent, ContentMask,
    Corners, Edges, Element, ElementId, FontWeight, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, Pixels, RenderOnce, SharedString, Window, WindowControlArea, canvas,
    div, point, prelude::*, px, quad, size, transparent_black,
};

use crate::motion::{self, Appear, GlideSpace, GlideValue, Side, Tint};
use crate::sizes::TOP_BAR_HEIGHT;
use crate::{Badge, Button, Logo, Mark, MarkKind, TextStyles, TooltipExt, icons};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Horizontal inset reserved for macOS traffic lights.
const MACOS_INSET: f32 = 88.0;

/// The height of the logo in the top bar: 18 px, so each cell of the mark is 3 px.
const LOGO_HEIGHT: f32 = 18.0;

/// How far the logo and the beta label sit apart.
const BRAND_GAP: f32 = 8.0;

/// How far the brand sits before the first mark.
const BRAND_MARGIN: f32 = 16.0;

/// How far apart the steps of a [`TopBarStep`] row sit.
const STEP_GAP: f32 = 28.0;

/// How far a step's number or check sits from its word.
const STEP_MARK_GAP: f32 = 7.0;

/// How far a mark's words sit from its count or badge.
const MARK_GAP: f32 = 6.0;

/// Where the sections and the bar stood on the last drawing, for the line under the
/// open section.
#[derive(Clone, Default)]
struct SectionGeometry {
    inner: Rc<RefCell<SectionGeometryState>>,
}

#[derive(Default)]
struct SectionGeometryState {
    bar: Option<Bounds<Pixels>>,
    row: Option<Bounds<Pixels>>,
    marks: HashMap<ElementId, Bounds<Pixels>>,
    /// The cell of WhatsApp, and whether a count ends it.
    whatsapp: Option<(Bounds<Pixels>, bool)>,
    email: Option<Bounds<Pixels>>,
    settings: Option<Bounds<Pixels>>,
}

impl SectionGeometry {
    fn set_bar(&self, bounds: Bounds<Pixels>) {
        self.inner.borrow_mut().bar = Some(bounds);
    }

    fn set_row(&self, bounds: Bounds<Pixels>) {
        self.inner.borrow_mut().row = Some(bounds);
    }

    fn set_mark(&self, key: ElementId, bounds: Bounds<Pixels>) {
        self.inner.borrow_mut().marks.insert(key, bounds);
    }

    fn set_whatsapp(&self, bounds: Bounds<Pixels>, counted: bool) {
        self.inner.borrow_mut().whatsapp = Some((bounds, counted));
    }

    fn set_email(&self, bounds: Bounds<Pixels>) {
        self.inner.borrow_mut().email = Some(bounds);
    }

    fn set_settings(&self, bounds: Bounds<Pixels>) {
        self.inner.borrow_mut().settings = Some(bounds);
    }
}

/// Which place the line under the open section belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
enum LineTarget {
    Mark(ElementId),
    WhatsApp,
    Email,
    Settings,
}

/// The one line under the open section, cut off with the row of sections.
struct SectionLine {
    target: Option<LineTarget>,
    geometry: SectionGeometry,
    color: Hsla,
    snap: bool,
}

#[derive(Clone, Copy, Debug)]
struct LineFade {
    from: f32,
    to: f32,
    start: Instant,
}

impl LineFade {
    fn new(value: f32, now: Instant) -> Self {
        Self {
            from: value,
            to: value,
            start: now,
        }
    }

    fn snap(&mut self, value: f32, now: Instant) {
        self.from = value;
        self.to = value;
        self.start = now;
    }

    fn set(&mut self, value: f32, now: Instant) {
        let current = self.value(now);
        self.from = current;
        self.to = value;
        self.start = now;
    }

    fn value(&self, now: Instant) -> f32 {
        if self.from == self.to {
            return self.to;
        }
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= motion::QUICK {
            return self.to;
        }
        let share = motion::ease(elapsed.as_secs_f32() / motion::QUICK.as_secs_f32());
        self.from + (self.to - self.from) * share
    }

    fn moving(&self, now: Instant) -> bool {
        self.from != self.to && now.saturating_duration_since(self.start) < motion::QUICK
    }
}

struct LineTrack {
    target: Option<LineTarget>,
    x: GlideValue,
    width: GlideValue,
    fade: LineFade,
}

#[derive(Clone, Copy)]
struct LineQuad {
    x: f32,
    width: f32,
    opacity: f32,
    clip: (f32, f32),
}

struct LineDraw {
    y: f32,
    row: Option<LineQuad>,
    right: Option<LineQuad>,
}

struct SectionLineState {
    viewport_width: f32,
    viewport_height: f32,
    row: LineTrack,
    right: LineTrack,
}

/// The line's place and width for one target, counted from the window.
fn line_metrics(target: &LineTarget, geometry: &SectionGeometryState) -> Option<(f32, f32)> {
    match target {
        LineTarget::Mark(key) => {
            let mark = geometry.marks.get(key)?;
            Some((f32::from(mark.left()), f32::from(mark.size.width)))
        }
        LineTarget::WhatsApp => {
            // The line stands out by two points on both sides. A count ends with its cell,
            // and an icon six points before it.
            let (cell, counted) = geometry.whatsapp?;
            let shorter = if counted { 2.0 } else { 8.0 };
            Some((
                f32::from(cell.left()) + 4.0,
                (f32::from(cell.size.width) - shorter).max(0.0),
            ))
        }
        LineTarget::Email => {
            let email = geometry.email?;
            Some((
                f32::from(email.left()) + 4.0,
                (f32::from(email.size.width) - 8.0).max(0.0),
            ))
        }
        LineTarget::Settings => {
            let settings = geometry.settings?;
            Some((
                f32::from(settings.left()) + 4.0,
                (f32::from(settings.size.width) - 8.0).max(0.0),
            ))
        }
    }
}

impl Element for SectionLine {
    type RequestLayoutState = AnyElement;
    type PrepaintState = Option<LineDraw>;

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::from("top-bar-line"))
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
        let mut child = div().size_full().into_any_element();
        let layout_id = child.request_layout(window, cx);
        (layout_id, child)
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<LineDraw> {
        let global_id = global_id.expect("the section line always has an id");
        let now = cx.background_executor().now();
        let reduce = cx.reduce_motion();
        let viewport = window.viewport_size();
        let viewport_width = viewport.width.as_f32();
        let viewport_height = viewport.height.as_f32();
        let geometry = self.geometry.inner.borrow();
        let bar = geometry.bar?;
        let y = f32::from(bar.bottom()) - 1.0;
        let clip_row = geometry
            .row
            .map(|row| (f32::from(row.left()), f32::from(row.right())))
            .unwrap_or((f32::from(bar.left()), f32::from(bar.right())));
        let clip_bar = (f32::from(bar.left()), f32::from(bar.right()));
        let desired = self.target.as_ref();
        let snap = self.snap || reduce;

        let draw = window.with_element_state::<SectionLineState, _>(global_id, |state, window| {
            let fresh = state.is_none();
            let mut state = state.unwrap_or_else(|| SectionLineState {
                viewport_width,
                viewport_height,
                row: LineTrack {
                    target: None,
                    x: GlideValue::new(0.0),
                    width: GlideValue::new(0.0),
                    fade: LineFade::new(0.0, now),
                },
                right: LineTrack {
                    target: None,
                    x: GlideValue::new(0.0),
                    width: GlideValue::new(0.0),
                    fade: LineFade::new(0.0, now),
                },
            });
            let resized =
                state.viewport_width != viewport_width || state.viewport_height != viewport_height;
            let snap = snap || fresh || resized;
            state.viewport_width = viewport_width;
            state.viewport_height = viewport_height;
            let mut moving = false;

            // The line under the row of sections.
            let row_visible = state.row.fade.value(now);
            if matches!(desired, Some(LineTarget::Mark(_))) {
                if let Some((x, width)) = desired.and_then(|target| line_metrics(target, &geometry))
                {
                    let changed = state.row.target.as_ref() != desired;
                    if snap {
                        state.row.fade.snap(1.0, now);
                        state.row.x.snap(x, now);
                        state.row.width.snap(width, now);
                    } else {
                        let hidden = row_visible <= 0.0;
                        state.row.fade.set(1.0, now);
                        if hidden {
                            state.row.x.snap(x, now);
                            state.row.width.snap(width, now);
                        } else {
                            moving |= state.row.x.set(x, now, reduce);
                            if changed || state.row.width.moving() {
                                moving |= state.row.width.set(width, now, reduce);
                            } else {
                                state.row.width.snap(width, now);
                            }
                        }
                    }
                    state.row.target = desired.cloned();
                }
            } else if snap {
                state.row.fade.snap(0.0, now);
            } else {
                state.row.fade.set(0.0, now);
            }
            moving |= state.row.fade.moving(now);

            // The line under WhatsApp, Email and Settings at the far end.
            let right_visible = state.right.fade.value(now);
            let right_wanted = matches!(
                desired,
                Some(LineTarget::WhatsApp | LineTarget::Email | LineTarget::Settings)
            );
            if right_wanted {
                if let Some((x, width)) = desired.and_then(|target| line_metrics(target, &geometry))
                {
                    let changed = state.right.target.as_ref() != desired;
                    if snap {
                        state.right.fade.snap(1.0, now);
                        state.right.x.snap(x, now);
                        state.right.width.snap(width, now);
                    } else {
                        let hidden = right_visible <= 0.0;
                        state.right.fade.set(1.0, now);
                        if hidden {
                            state.right.x.snap(x, now);
                            state.right.width.snap(width, now);
                        } else if changed {
                            moving |= state.right.x.set(x, now, reduce);
                            moving |= state.right.width.set(width, now, reduce);
                        } else {
                            if state.right.x.moving() {
                                moving |= state.right.x.set(x, now, reduce);
                            } else {
                                state.right.x.snap(x, now);
                            }
                            if state.right.width.moving() {
                                moving |= state.right.width.set(width, now, reduce);
                            } else {
                                state.right.width.snap(width, now);
                            }
                        }
                    }
                    state.right.target = desired.cloned();
                }
            } else if snap {
                state.right.fade.snap(0.0, now);
            } else {
                state.right.fade.set(0.0, now);
            }
            moving |= state.right.fade.moving(now);

            if moving {
                window.request_animation_frame();
            }

            let row_opacity = state.row.fade.value(now);
            let right_opacity = state.right.fade.value(now);
            let row = (row_opacity > 0.001).then(|| LineQuad {
                x: state.row.x.value(),
                width: state.row.width.value(),
                opacity: row_opacity,
                clip: clip_row,
            });
            let right = (right_opacity > 0.001).then(|| LineQuad {
                x: state.right.x.value(),
                width: state.right.width.value(),
                opacity: right_opacity,
                clip: clip_bar,
            });
            (Some(LineDraw { y, row, right }), state)
        });
        child.prepaint(window, cx);
        draw
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        draw: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(draw) = draw else {
            return;
        };
        let color = self.color;
        for piece in [draw.row, draw.right].into_iter().flatten() {
            if piece.width <= 0.0 || piece.clip.1 <= piece.clip.0 {
                continue;
            }
            let mask = ContentMask {
                bounds: Bounds::new(
                    point(px(piece.clip.0), px(0.0)),
                    size(px(piece.clip.1 - piece.clip.0), px(draw.y + 6.0)),
                ),
            };
            let line = Bounds::new(
                point(px(piece.x), px(draw.y)),
                size(px(piece.width), px(2.0)),
            );
            window.with_content_mask(Some(mask), |window| {
                window.paint_quad(quad(
                    line,
                    Corners::all(px(0.0)),
                    color.opacity(piece.opacity),
                    Edges::<Pixels>::default(),
                    transparent_black(),
                    BorderStyle::default(),
                ));
            });
        }
        child.paint(window, cx);
    }
}

/// Where one step of a [`TopBarStep`] row stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StepState {
    /// Still ahead.
    #[default]
    Later,
    /// The step under way.
    Now,
    /// Finished.
    Done,
}

/// One step in a row of steps in the [`TopBar`].
#[derive(IntoElement)]
pub struct TopBarStep {
    word: SharedString,
    state: StepState,
    number: usize,
}

impl TopBarStep {
    /// Creates a new step with its word, still ahead.
    pub fn new(word: impl Into<SharedString>) -> Self {
        Self {
            word: word.into(),
            state: StepState::Later,
            number: 1,
        }
    }

    /// Sets where the step stands.
    pub fn state(mut self, state: StepState) -> Self {
        self.state = state;
        self
    }

    /// Sets the number shown before the word.
    fn number(mut self, number: usize) -> Self {
        self.number = number;
        self
    }
}

struct StepTintState {
    tint: Tint,
    ink: Hsla,
    soft: Hsla,
}

/// One step of a step row, its colour moving softly as its state changes.
struct StepTint {
    id: ElementId,
    word: SharedString,
    state: StepState,
    number: usize,
}

impl Element for StepTint {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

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
        let global_id = global_id.expect("a step always has an id");
        let colors = cx.theme().colors;
        let now = cx.background_executor().now();
        let reduce = cx.reduce_motion();
        let target = match self.state {
            StepState::Later => colors.soft,
            StepState::Now | StepState::Done => colors.ink,
        };
        let root = window.with_element_state::<StepTintState, _>(global_id, |state_box, window| {
            let fresh = state_box.is_none();
            let mut state = state_box.unwrap_or_else(|| StepTintState {
                tint: Tint::new(target).duration(motion::QUICK),
                ink: colors.ink,
                soft: colors.soft,
            });
            let theme_changed = state.ink != colors.ink || state.soft != colors.soft;
            state.ink = colors.ink;
            state.soft = colors.soft;
            if fresh || reduce || theme_changed {
                state.tint.snap(target, now);
            } else if state.tint.set(target, now, reduce) {
                window.request_animation_frame();
            }
            let color = state.tint.color(now);
            let element = div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(STEP_MARK_GAP))
                .h_full()
                .text_strong()
                .text_color(color)
                .whitespace_nowrap()
                .child(match self.state {
                    StepState::Done => Mark::new(MarkKind::Check).into_any_element(),
                    StepState::Later | StepState::Now => div()
                        .text_body()
                        .text_color(color)
                        .child(self.number.to_string())
                        .into_any_element(),
                })
                .child(self.word.clone())
                .when(self.state == StepState::Now, |this| {
                    this.child(
                        div()
                            .absolute()
                            .left(px(0.0))
                            .right(px(0.0))
                            .bottom(px(-1.0))
                            .h(px(2.0))
                            .bg(color),
                    )
                })
                .into_any_element();
            (element, state)
        });
        let mut child = root;
        let layout_id = child.request_layout(window, cx);
        (layout_id, child)
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}

impl RenderOnce for TopBarStep {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let TopBarStep {
            word,
            state,
            number,
        } = self;
        StepTint {
            id: word.clone().into(),
            word,
            state,
            number,
        }
    }
}

/// Where the top bar and its marks were drawn, in window coordinates.
#[derive(Clone, Debug, Default)]
pub struct TopBarBounds {
    inner: Rc<RefCell<TopBarBoundsState>>,
}

#[derive(Debug, Default)]
struct TopBarBoundsState {
    bar: Option<Bounds<Pixels>>,
    row: Option<Bounds<Pixels>>,
    marks: Vec<Option<Bounds<Pixels>>>,
    email: Option<Bounds<Pixels>>,
}

impl TopBarBounds {
    /// Creates an empty record of where the top bar and its marks are drawn.
    pub fn new() -> Self {
        Self::default()
    }

    /// Where the whole bar was drawn.
    pub fn bar(&self) -> Option<Bounds<Pixels>> {
        self.inner.borrow().bar
    }

    /// Where the clipped row that holds the marks was drawn.
    pub fn row(&self) -> Option<Bounds<Pixels>> {
        self.inner.borrow().row
    }

    /// Where the mark at `index` in the bar was drawn.
    pub fn mark(&self, index: usize) -> Option<Bounds<Pixels>> {
        self.inner.borrow().marks.get(index).copied().flatten()
    }

    /// Where the email mark was drawn.
    pub fn email(&self) -> Option<Bounds<Pixels>> {
        self.inner.borrow().email
    }

    fn set_email(&self, bounds: Bounds<Pixels>) {
        self.inner.borrow_mut().email = Some(bounds);
    }

    fn set_bar(&self, bounds: Bounds<Pixels>) {
        self.inner.borrow_mut().bar = Some(bounds);
    }

    fn set_row(&self, bounds: Bounds<Pixels>) {
        self.inner.borrow_mut().row = Some(bounds);
    }

    fn set_mark(&self, index: usize, bounds: Bounds<Pixels>) {
        let mut inner = self.inner.borrow_mut();
        if inner.marks.len() <= index {
            inner.marks.resize(index + 1, None);
        }
        inner.marks[index] = Some(bounds);
    }

    fn clear_marks(&self) {
        self.inner.borrow_mut().marks.clear();
    }
}

/// The top bar: a draggable strip holding either the workspace's logo, beta label, view
/// marks and at most one notice at its right end, or a centred row of steps.
#[derive(IntoElement, Default)]
pub struct TopBar {
    brand: bool,
    pane: bool,
    marks: Vec<TopBarMark>,
    steps: Vec<TopBarStep>,
    notice: Option<TopBarNotice>,
    aside: Option<SharedString>,
    whatsapp: Option<(u64, bool)>,
    on_whatsapp_click: Option<ClickHandler>,
    email: bool,
    email_unread: u64,
    email_active: bool,
    on_email_click: Option<ClickHandler>,
    settings: bool,
    settings_active: bool,
    on_settings_click: Option<ClickHandler>,
    bounds: Option<TopBarBounds>,
    motion: bool,
}

impl TopBar {
    /// Creates an empty top bar.
    pub fn new() -> Self {
        Self::default()
    }

    /// Shows Blank's logo with the beta label at the left of the bar. A bar of steps
    /// never shows them.
    pub fn brand(mut self) -> Self {
        self.brand = true;
        self
    }

    /// Makes the bar a pane's own top bar: 38 px high, no room for window buttons, 14 px
    /// at the left and 12 px at the right, with its marks 12 px apart.
    pub fn pane(mut self) -> Self {
        self.pane = true;
        self
    }

    /// Appends a clickable mark to the bar.
    pub fn mark(mut self, mark: TopBarMark) -> Self {
        self.marks.push(mark);
        self
    }

    /// Appends one step to the bar's row of steps.
    pub fn step(mut self, step: TopBarStep) -> Self {
        self.steps.push(step);
        self
    }

    /// Puts one clickable notice at the right end of the bar.
    pub fn notice(mut self, notice: TopBarNotice) -> Self {
        self.notice = Some(notice);
        self
    }

    /// Puts a quiet line of context at the right end of the bar, before the Settings button.
    pub fn aside(mut self, aside: impl Into<SharedString>) -> Self {
        self.aside = Some(aside.into());
        self
    }

    /// Shows the WhatsApp button before Email, marked as the current place while `active` is
    /// true, with `waiting` beside its icon when chats wait for an answer.
    pub fn whatsapp(mut self, waiting: u64, active: bool) -> Self {
        self.whatsapp = Some((waiting, active));
        self
    }

    /// Registers a click handler for the WhatsApp button.
    pub fn on_whatsapp_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_whatsapp_click = Some(Box::new(handler));
        self
    }

    /// Shows the Email button beside Settings, marked as the current place while `active`
    /// is true, with `unread` beside its icon when there are any unread threads.
    pub fn email(mut self, unread: u64, active: bool) -> Self {
        self.email = true;
        self.email_unread = unread;
        self.email_active = active;
        self
    }

    /// Registers a click handler for the Email button.
    pub fn on_email_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_email_click = Some(Box::new(handler));
        self
    }

    /// Shows the Settings button at the far right of the bar, marked as the current place
    /// while `active` is true.
    pub fn settings(mut self, active: bool) -> Self {
        self.settings = true;
        self.settings_active = active;
        self
    }

    /// Records where the bar, its marks row and its marks are drawn.
    pub fn record_tabs(mut self, bounds: TopBarBounds) -> Self {
        self.bounds = Some(bounds);
        self
    }

    /// Lets the marks glide and fade when they change. Without this they stand
    /// at rest as they are drawn.
    pub fn motion(mut self, motion: bool) -> Self {
        self.motion = motion;
        self
    }

    /// Registers a click handler for the Settings button.
    pub fn on_settings_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_settings_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for TopBar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let leading_inset = if self.pane {
            px(14.0)
        } else if cfg!(target_os = "macos") {
            px(MACOS_INSET)
        } else {
            px(16.0)
        };
        let TopBar {
            brand,
            pane,
            marks,
            steps,
            notice,
            aside,
            whatsapp,
            on_whatsapp_click,
            email,
            email_unread,
            email_active,
            on_email_click,
            settings,
            settings_active,
            on_settings_click,
            bounds,
            motion: moving,
        } = self;
        let has_steps = !steps.is_empty();
        let notice = if has_steps { None } else { notice };
        let has_notice = notice.is_some();
        let marks = if has_steps { Vec::new() } else { marks };
        let aside = if has_steps { None } else { aside };
        let show_brand = brand && !has_steps && !pane;
        if has_steps && let Some(bounds) = bounds.as_ref() {
            bounds.clear_marks();
        }

        let geometry = SectionGeometry::default();
        let active_mark = marks
            .iter()
            .find(|mark| mark.active)
            .map(|mark| mark.id.clone());
        let line_target = if let Some(id) = active_mark {
            Some(LineTarget::Mark(id))
        } else if whatsapp.is_some_and(|(_, active)| active) {
            Some(LineTarget::WhatsApp)
        } else if email_active {
            Some(LineTarget::Email)
        } else if settings_active {
            Some(LineTarget::Settings)
        } else {
            None
        };
        let snap = !moving;
        let space = GlideSpace::new();
        let marks: Vec<AnyElement> = marks
            .into_iter()
            .enumerate()
            .map(|(index, mut mark)| {
                if snap {
                    mark.snap = true;
                }
                let key = mark.id.clone();
                let active = mark.active;
                let mark_geometry = geometry.clone();
                let mark_key = key.clone();
                let cell = bounds.as_ref().cloned();
                let mut wrapper = div().relative().flex_none().h_full().child(
                    canvas(
                        move |bounds, _, _| {
                            mark_geometry.set_mark(mark_key.clone(), bounds);
                            if let Some(cell) = &cell {
                                cell.set_mark(index, bounds);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                );
                let glide = space.glide(key, mark).skip(snap);
                let glide = if active {
                    glide
                } else {
                    glide.ground(colors.bg)
                };
                wrapper = wrapper.child(glide);
                wrapper.into_any_element()
            })
            .collect();

        let mut row_inner = div()
            .id("top-bar-marks")
            .relative()
            .flex()
            .flex_row()
            .items_stretch()
            .gap(px(if pane { 12.0 } else { 22.0 }))
            .h_full()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .children(marks);
        let row_geometry = geometry.clone();
        let row_cell = bounds.clone();
        row_inner = row_inner.child(
            canvas(
                move |bounds, _, _| {
                    row_geometry.set_row(bounds);
                    if let Some(cell) = &row_cell {
                        cell.set_row(bounds);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
        let row = space.frame(point(px(0.0), px(0.0)), row_inner);

        let mut bar = div()
            .relative()
            .flex()
            .flex_row()
            .items_stretch()
            .when(has_notice, |this| this.gap(px(2.0)))
            .w_full()
            .h(px(if pane { 38.0 } else { TOP_BAR_HEIGHT }))
            .bg(colors.bg)
            .border_b_1()
            .border_color(colors.line)
            .pl(leading_inset)
            .pr(px(if pane { 12.0 } else { 16.0 }))
            .when(!pane, |this| {
                this.window_control_area(WindowControlArea::Drag)
            })
            .when(show_brand, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(BRAND_GAP))
                        .mr(px(BRAND_MARGIN))
                        .h_full()
                        .child(Logo::new().height(LOGO_HEIGHT))
                        .child(
                            div()
                                .flex_none()
                                .text_body()
                                .text_color(colors.soft)
                                .whitespace_nowrap()
                                .child("(beta)"),
                        ),
                )
            })
            .child(row)
            .when_some(notice, |this, notice| this.child(notice))
            .when_some(aside, |this, aside| {
                this.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .h_full()
                        .ml(px(12.0))
                        .text_body()
                        .text_color(colors.soft)
                        .whitespace_nowrap()
                        .child(aside),
                )
            })
            .when(has_steps, |this| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .flex()
                        .flex_row()
                        .items_stretch()
                        .justify_center()
                        .gap(px(STEP_GAP))
                        .overflow_hidden()
                        .children(
                            steps
                                .into_iter()
                                .enumerate()
                                .map(|(index, step)| step.number(index + 1)),
                        ),
                )
            })
            .when_some(whatsapp, |this, (waiting, _)| {
                let button = Button::new("top-bar-whatsapp-button", "")
                    .quiet()
                    .icon_only(icons::MESSAGE_CIRCLE);
                let whatsapp_geometry = geometry.clone();
                let mut wrapper = div()
                    .id("top-bar-whatsapp")
                    .with_tooltip("WhatsApp")
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h_full()
                    .ml(px(8.0))
                    .cursor_pointer()
                    .child(button)
                    .when(waiting > 0, |this| {
                        this.child(Badge::new(waiting).prepared())
                    })
                    .child(
                        canvas(
                            move |bounds, _, _| whatsapp_geometry.set_whatsapp(bounds, waiting > 0),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    );
                if let Some(handler) = on_whatsapp_click {
                    wrapper = wrapper.on_click(move |event, window, cx| handler(event, window, cx));
                }
                this.child(wrapper)
            })
            .when(email, |this| {
                let button = Button::new("top-bar-email-button", "")
                    .quiet()
                    .icon_only(icons::MAIL);
                let mut wrapper = div()
                    .id("top-bar-email")
                    .with_tooltip("Email")
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h_full()
                    .ml(px(8.0))
                    .cursor_pointer()
                    .child(button)
                    .when(email_unread > 0, |this| {
                        this.child(Badge::new(email_unread).prepared())
                    });
                let email_geometry = geometry.clone();
                let email_cell = bounds.clone();
                wrapper = wrapper.child(
                    canvas(
                        move |bounds, _, _| {
                            email_geometry.set_email(bounds);
                            if let Some(cell) = &email_cell {
                                cell.set_email(bounds);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                );
                if let Some(handler) = on_email_click {
                    wrapper = wrapper.on_click(move |event, window, cx| handler(event, window, cx));
                }
                this.child(wrapper)
            })
            .when(settings, |this| {
                let mut button = Button::new("top-bar-settings-button", "")
                    .quiet()
                    .icon_only(icons::SETTINGS);
                if let Some(handler) = on_settings_click {
                    button = button.on_click(move |event, window, cx| handler(event, window, cx));
                }
                let settings_geometry = geometry.clone();
                this.child(
                    div()
                        .relative()
                        .flex()
                        .flex_none()
                        .items_center()
                        .h_full()
                        .ml(px(8.0))
                        .child(
                            div()
                                .id("top-bar-settings")
                                .with_tooltip("Settings")
                                .child(button),
                        )
                        .child(
                            canvas(
                                move |bounds, _, _| settings_geometry.set_settings(bounds),
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                        ),
                )
            });
        let bar_geometry = geometry.clone();
        let bar_cell = bounds.clone();
        bar = bar.child(
            canvas(
                move |bounds, _, _| {
                    bar_geometry.set_bar(bounds);
                    if let Some(cell) = &bar_cell {
                        cell.set_bar(bounds);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
        bar = bar.child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(SectionLine {
                    target: line_target,
                    geometry: geometry.clone(),
                    color: colors.ink,
                    snap,
                }),
        );
        bar
    }
}

/// One clickable notice at the right end of the [`TopBar`]: a look mark, a few words and
/// an optional button beside them.
#[derive(IntoElement)]
pub struct TopBarNotice {
    id: ElementId,
    words: SharedString,
    on_click: Option<ClickHandler>,
    button: Option<Button>,
}

impl TopBarNotice {
    /// Creates a new notice with an element ID and its words.
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            words: words.into(),
            on_click: None,
            button: None,
        }
    }

    /// Registers a click handler for the notice.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    /// Puts a button beside the notice's words.
    pub fn button(mut self, button: Button) -> Self {
        self.button = Some(button);
        self
    }
}

impl RenderOnce for TopBarNotice {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let TopBarNotice {
            id,
            words,
            on_click,
            button,
        } = self;

        div()
            .id(id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .pl(px(10.0))
            .h_full()
            .text_strong()
            .text_color(colors.soft)
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(move |style| style.text_color(colors.ink))
            .when_some(on_click, |this, handler| {
                this.on_click(move |event, window, cx| handler(event, window, cx))
            })
            .child(Mark::new(MarkKind::Look))
            .child(div().flex_none().child(words))
            .when_some(button, |this, button| this.child(button))
    }
}

/// The quiet count after a mark's name, fading a changed number in place without
/// changing the room it takes after the first frame.
struct CountSlot {
    count: Option<SharedString>,
    pencil_count: bool,
    snap: bool,
}

struct CountSlotState {
    initialized: bool,
    shown: Option<SharedString>,
    generation: u64,
    leaving: Option<(SharedString, u64, Instant)>,
}

impl Element for CountSlot {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::from("top-bar-count"))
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
        let global_id = global_id.expect("a count slot always has an id");
        let colors = cx.theme().colors;
        let reduce = cx.reduce_motion();
        let now = cx.background_executor().now();
        let text = self.count.clone();
        let pencil = self.pencil_count;
        let snap = self.snap || reduce;
        let words_color = if pencil { colors.wait } else { colors.soft };
        window.with_element_state::<CountSlotState, _>(global_id, |state, window| {
            let mut state = state.unwrap_or(CountSlotState {
                initialized: false,
                shown: None,
                generation: 0,
                leaving: None,
            });
            let first = !state.initialized;
            state.initialized = true;
            if let Some((_, _, started)) = &state.leaving {
                if snap || now.saturating_duration_since(*started) >= motion::QUICK {
                    state.leaving = None;
                } else {
                    window.request_animation_frame();
                }
            }
            if first || snap {
                if first || state.shown != text {
                    state.generation = state.generation.wrapping_add(1);
                    state.shown = text.clone();
                }
                state.leaving = None;
            } else if state.shown != text {
                if let Some(old) = state.shown.take() {
                    state.leaving = Some((old, state.generation, now));
                }
                state.generation = state.generation.wrapping_add(1);
                state.shown = text.clone();
            }
            let mut wrapper = div()
                .relative()
                .flex()
                .items_center()
                .h_full()
                .ml(px(-MARK_GAP));
            match &state.shown {
                Some(shown) => {
                    let flow = div()
                        .flex()
                        .items_center()
                        .h_full()
                        .pl(px(MARK_GAP))
                        .text_meta()
                        .when(pencil, |this| this.font_weight(FontWeight::SEMIBOLD))
                        .text_color(words_color)
                        .child(shown.clone());
                    wrapper = wrapper.child(
                        Appear::new(("top-bar-count-in", state.generation), flow)
                            .duration(motion::QUICK)
                            .skip(first || snap),
                    );
                }
                None => {
                    wrapper = wrapper.child(div().h_full().w(px(0.0)));
                }
            }
            if let Some((old, generation, _)) = &state.leaving {
                let leaving = div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(px(MARK_GAP))
                    .text_meta()
                    .when(pencil, |this| this.font_weight(FontWeight::SEMIBOLD))
                    .text_color(words_color)
                    .child(old.clone())
                    .with_animation(
                        ("top-bar-count-out", *generation),
                        Animation::new(motion::QUICK).with_easing(motion::ease),
                        |this, delta| this.opacity(1.0 - delta),
                    );
                wrapper = wrapper.child(leaving);
            }
            let mut child = wrapper.into_any_element();
            let layout_id = child.request_layout(window, cx);
            ((layout_id, child), state)
        })
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}

/// The badge after a mark's name, keeping its place while a fading number leaves.
struct BadgeSlot {
    count: Option<u64>,
}

struct BadgeSlotState {
    initialized: bool,
    shown: Option<u64>,
    leaving: Option<(u64, Instant)>,
}

impl Element for BadgeSlot {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::from("top-bar-badge-slot"))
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
        let global_id = global_id.expect("a badge slot always has an id");
        let reduce = cx.reduce_motion();
        let now = cx.background_executor().now();
        let count = self.count;
        window.with_element_state::<BadgeSlotState, _>(global_id, |state, window| {
            let mut state = state.unwrap_or(BadgeSlotState {
                initialized: false,
                shown: None,
                leaving: None,
            });
            let first = !state.initialized;
            state.initialized = true;
            if let Some((_, started)) = state.leaving
                && (reduce || now.saturating_duration_since(started) >= motion::CLOSE)
            {
                state.leaving = None;
            }
            let element: AnyElement = match count {
                Some(n) if n > 0 => {
                    state.leaving = None;
                    state.shown = Some(n);
                    let badge = div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .child(Badge::new(n).prepared());
                    Appear::new(("top-bar-badge", n), badge)
                        .from(Side::Below)
                        .skip(first)
                        .into_any_element()
                }
                _ => {
                    if let Some(prev) = state.shown.filter(|prev| *prev > 0)
                        && !first
                        && !reduce
                        && state.leaving.is_none()
                    {
                        state.leaving = Some((prev, now));
                    }
                    state.shown = Some(0);
                    let mut anchor = div().relative().w(px(0.0)).h_full().ml(px(-MARK_GAP));
                    if let Some((old, _)) = state.leaving {
                        anchor = anchor.child(
                            div()
                                .absolute()
                                .left(px(MARK_GAP))
                                .top_0()
                                .h_full()
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .with_animation(
                                            ("top-bar-badge-out", old),
                                            Animation::new(motion::CLOSE).with_easing(motion::ease),
                                            |this, delta| this.opacity(1.0 - delta),
                                        )
                                        .child(Badge::new(old).prepared()),
                                ),
                        );
                    }
                    anchor.into_any_element()
                }
            };
            let mut child = element;
            let layout_id = child.request_layout(window, cx);
            ((layout_id, child), state)
        })
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}

/// One clickable view mark in the [`TopBar`].
#[derive(IntoElement)]
pub struct TopBarMark {
    id: ElementId,
    label: SharedString,
    count: Option<SharedString>,
    pencil_count: bool,
    badge: Option<u64>,
    active: bool,
    snap: bool,
    on_click: Option<ClickHandler>,
}

impl TopBarMark {
    /// Creates a new mark with an element ID and label.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            count: None,
            pencil_count: false,
            badge: None,
            active: false,
            snap: false,
            on_click: None,
        }
    }

    /// The small number after the name.
    pub fn count(mut self, count: impl Into<SharedString>) -> Self {
        self.count = Some(count.into());
        self
    }

    /// Draws the count in the pencil colour.
    pub fn pencil_count(mut self) -> Self {
        self.pencil_count = true;
        self
    }

    /// Shows a round prepared-tone badge after the name in place of the quiet count.
    pub fn badge(mut self, count: u64) -> Self {
        self.badge = Some(count);
        self
    }

    /// Marks the view that is open.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Registers a click handler for the mark.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

struct MarkTintState {
    tint: Tint,
    ink: Hsla,
    soft: Hsla,
}

/// A mark's root, moving its name's colour between soft and dark.
struct AnimatedMark {
    id: ElementId,
    label: SharedString,
    count: Option<SharedString>,
    pencil_count: bool,
    badge: Option<u64>,
    active: bool,
    snap: bool,
    on_click: Option<ClickHandler>,
}

impl Element for AnimatedMark {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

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
        let global_id = global_id.expect("a mark always has an id");
        let colors = cx.theme().colors;
        let now = cx.background_executor().now();
        let reduce = cx.reduce_motion();
        let target = if self.active { colors.ink } else { colors.soft };
        let snap = self.snap || reduce;
        let included = self.badge.is_none();
        let root = window.with_element_state::<MarkTintState, _>(global_id, |state_box, window| {
            let fresh = state_box.is_none();
            let mut state = state_box.unwrap_or_else(|| MarkTintState {
                tint: Tint::new(target).duration(motion::QUICK),
                ink: colors.ink,
                soft: colors.soft,
            });
            let theme_changed = state.ink != colors.ink || state.soft != colors.soft;
            state.ink = colors.ink;
            state.soft = colors.soft;
            if fresh || snap || theme_changed {
                state.tint.snap(target, now);
            } else if state.tint.set(target, now, reduce) {
                window.request_animation_frame();
            }
            let color = state.tint.color(now);
            let mut root = div()
                .id(self.id.clone())
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(MARK_GAP))
                .h_full()
                .text_strong()
                .text_color(color)
                .cursor_pointer()
                .hover(move |style| style.text_color(colors.ink));
            if let Some(handler) = self.on_click.take() {
                root = root.on_click(move |event, window, cx| handler(event, window, cx));
            }
            root = root
                .child(self.label.clone())
                .child(BadgeSlot { count: self.badge });
            if included {
                root = root.child(CountSlot {
                    count: self.count.clone(),
                    pencil_count: self.pencil_count,
                    snap: self.snap,
                });
            }
            let shown = Appear::new("top-bar-mark-in", root)
                .duration(motion::QUICK)
                .skip(self.snap);
            (shown, state)
        });
        let mut child = root.into_any_element();
        let layout_id = child.request_layout(window, cx);
        (layout_id, child)
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}

impl RenderOnce for TopBarMark {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let TopBarMark {
            id,
            label,
            count,
            pencil_count,
            badge,
            active,
            snap,
            on_click,
        } = self;
        AnimatedMark {
            id,
            label,
            count,
            pencil_count,
            badge,
            active,
            snap,
            on_click,
        }
    }
}
