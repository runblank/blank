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

use crate::motion::{self, Appear, GlideSpace, Side, Tint};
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
    Email,
    Settings,
}

/// The one line under the open section, cut off with the row of sections.
struct SectionLine {
    target: LineTarget,
    geometry: SectionGeometry,
    color: Hsla,
}

impl Element for SectionLine {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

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
        let geometry = self.geometry.inner.borrow();
        let Some(bar) = geometry.bar else {
            return;
        };
        let y = bar.bottom() - px(2.0);
        let (x, width, clip) = match &self.target {
            LineTarget::Mark(key) => {
                let Some(mark) = geometry.marks.get(key) else {
                    return;
                };
                let clip = geometry
                    .row
                    .map(|row| (row.left(), row.right()))
                    .unwrap_or((bar.left(), bar.right()));
                (mark.left(), mark.size.width, clip)
            }
            LineTarget::Email => {
                let Some(email) = geometry.email else {
                    return;
                };
                (
                    email.left() + px(4.0),
                    (email.size.width - px(8.0)).max(px(0.0)),
                    (bar.left(), bar.right()),
                )
            }
            LineTarget::Settings => {
                let Some(settings) = geometry.settings else {
                    return;
                };
                (
                    settings.left() + px(4.0),
                    (settings.size.width - px(8.0)).max(px(0.0)),
                    (bar.left(), bar.right()),
                )
            }
        };
        if width <= px(0.0) || clip.1 <= clip.0 {
            return;
        }
        let mask = ContentMask {
            bounds: Bounds::new(
                point(clip.0, px(0.0)),
                size(clip.1 - clip.0, bar.bottom() + px(4.0)),
            ),
        };
        let line = Bounds::new(point(x, y), size(width, px(2.0)));
        let color = self.color;
        window.with_content_mask(Some(mask), |window| {
            window.paint_quad(quad(
                line,
                Corners::all(px(0.0)),
                color,
                Edges::<Pixels>::default(),
                transparent_black(),
                BorderStyle::default(),
            ));
        });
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

impl RenderOnce for TopBarStep {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let TopBarStep {
            word,
            state,
            number,
        } = self;
        let text_color = match state {
            StepState::Later => colors.soft,
            StepState::Now => colors.ink,
            StepState::Done => colors.ink,
        };

        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(STEP_MARK_GAP))
            .h_full()
            .text_strong()
            .text_color(text_color)
            .whitespace_nowrap()
            .child(match state {
                StepState::Done => Mark::new(MarkKind::Check).into_any_element(),
                StepState::Later | StepState::Now => div()
                    .text_body()
                    .text_color(text_color)
                    .child(number.to_string())
                    .into_any_element(),
            })
            .child(word)
            .when(state == StepState::Now, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .right(px(0.0))
                        .bottom(px(-1.0))
                        .h(px(2.0))
                        .bg(colors.ink),
                )
            })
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
    marks: Vec<TopBarMark>,
    steps: Vec<TopBarStep>,
    notice: Option<TopBarNotice>,
    aside: Option<SharedString>,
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
        let leading_inset = if cfg!(target_os = "macos") {
            px(MACOS_INSET)
        } else {
            px(16.0)
        };
        let TopBar {
            brand,
            marks,
            steps,
            notice,
            aside,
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
        let show_brand = brand && !has_steps;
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
                wrapper = wrapper.child(space.glide(key, mark).skip(snap).ground(colors.bg));
                wrapper.into_any_element()
            })
            .collect();

        let mut row_inner = div()
            .id("top-bar-marks")
            .relative()
            .flex()
            .flex_row()
            .items_stretch()
            .gap(px(22.0))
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
            .h(px(TOP_BAR_HEIGHT))
            .bg(colors.bg)
            .border_b_1()
            .border_color(colors.line)
            .pl(leading_inset)
            .pr(px(16.0))
            .window_control_area(WindowControlArea::Drag)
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
        if let Some(target) = line_target {
            bar = bar.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(SectionLine {
                        target,
                        geometry: geometry.clone(),
                        color: colors.ink,
                    }),
            );
        }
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
