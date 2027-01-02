//! Shared motion for Blank: short, calm moves that show what changed.
//!
//! Every piece here follows [`App::reduce_motion`](gpui::App::reduce_motion).
//! The speeds below are the only times a piece uses, and every moving thing
//! follows the same curve, [`ease`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationElement, AnimationExt, AnyElement, App, BorderStyle, Bounds, ContentMask,
    Context, Corners, DispatchPhase, Edges, Element, ElementId, GlobalElementId, HitboxBehavior,
    Hsla, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseUpEvent,
    ParentElement, Pixels, Point, Rgba, SharedString, SpringConfig, SpringState, Styled, Task,
    Window, div, point, px, quad, transparent_black,
};

use crate::ui_font_features;

/// Time for menus, choices and small things that appear.
pub const QUICK: Duration = Duration::from_millis(120);
/// Time for a record, Settings, or a window part that opens.
pub const OPEN: Duration = Duration::from_millis(180);
/// Time for anything that goes away.
pub const CLOSE: Duration = Duration::from_millis(120);
/// Time for a row, card or marker going to a new place, or room made or closed.
pub const GLIDE: Duration = Duration::from_millis(220);
/// Time for numbers counting and charts growing.
pub const COUNT: Duration = Duration::from_millis(280);
/// Time for the soft colour that marks a new row.
pub const LIT: Duration = Duration::from_millis(900);

/// The one curve every motion follows: quick at the start, soft at the end.
///
/// It matches the CSS curve `cubic-bezier(0.23, 1, 0.32, 1)`.
pub fn ease(progress: f32) -> f32 {
    let target = progress.clamp(0.0, 1.0);
    if target <= 0.0 {
        return 0.0;
    }
    if target >= 1.0 {
        return 1.0;
    }

    // Solve the curve's x coordinate for `target`, then read its y.
    let mut low = 0.0_f32;
    let mut high = 1.0_f32;
    let mut t = target;
    for _ in 0..20 {
        t = (low + high) * 0.5;
        let x = bezier(t, 0.23, 0.32);
        if x < target {
            low = t;
        } else {
            high = t;
        }
    }
    bezier(t, 1.0, 1.0)
}

/// One coordinate of a cubic Bezier curve at `t`, with fixed end points 0 and 1.
fn bezier(t: f32, first_handle: f32, second_handle: f32) -> f32 {
    let from_end = 1.0 - t;
    3.0 * from_end * from_end * t * first_handle
        + 3.0 * from_end * t * t * second_handle
        + t * t * t
}

/// How far a slide moves when the caller gives no distance, in pixels.
const DEFAULT_SLIDE_DISTANCE: f32 = 8.0;

/// Which side an element slides from when it appears, or toward when it leaves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    /// Fade only, with no slide.
    #[default]
    None,
    /// From or toward the right.
    Right,
    /// From or toward the left.
    Left,
    /// From or toward the top.
    Above,
    /// From or toward the bottom.
    Below,
}

impl Side {
    /// The offset toward this side by `amount` points.
    pub(crate) fn offset(self, amount: f32) -> Point<Pixels> {
        match self {
            Side::None => point(px(0.0), px(0.0)),
            Side::Right => point(px(amount), px(0.0)),
            Side::Left => point(px(-amount), px(0.0)),
            Side::Above => point(px(0.0), px(-amount)),
            Side::Below => point(px(0.0), px(amount)),
        }
    }
}

/// Fades a new element in while sliding it a few pixels to its place.
///
/// The element plays only when its `id` is first drawn; while the same `id`
/// stays on screen it is left alone. Pass `skip(true)` when the element was
/// not opened by a click, such as the first drawing of a screen or something
/// opened by a keyboard shortcut. `element` must be a styled element, such as
/// a `div`, because its opacity is set while it fades.
pub struct Appear<E> {
    id: ElementId,
    element: Option<E>,
    from: Side,
    distance: f32,
    duration: Duration,
    skip: bool,
}

impl<E: Styled + IntoElement + 'static> Appear<E> {
    /// Fades `element` in with `id`.
    pub fn new(id: impl Into<ElementId>, element: E) -> Self {
        Self {
            id: id.into(),
            element: Some(element),
            from: Side::None,
            distance: DEFAULT_SLIDE_DISTANCE,
            duration: QUICK,
            skip: false,
        }
    }

    /// Sets the side the element slides in from.
    pub fn from(mut self, from: Side) -> Self {
        self.from = from;
        self
    }

    /// Sets how many pixels the element slides in from. Defaults to 8.
    pub fn distance(mut self, distance: f32) -> Self {
        self.distance = distance;
        self
    }

    /// Sets how long the appear takes. Use [`QUICK`], [`OPEN`] or another
    /// speed from this module.
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    /// Says whether this drawing of a new element should stay still.
    ///
    /// A skip on the first drawing keeps that `id` at rest for as long as it
    /// stays on screen; it does not delay the motion to a later drawing.
    pub fn skip(mut self, skip: bool) -> Self {
        self.skip = skip;
        self
    }
}

struct AppearState {
    start: Instant,
}

impl<E: Styled + IntoElement + 'static> Element for Appear<E> {
    type RequestLayoutState = (AnyElement, Point<Pixels>);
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
        let global_id = global_id.expect("an appear element always has an id");
        window.with_element_state::<AppearState, _>(global_id, |state, window| {
            let now = cx.background_executor().now();
            let reduce_motion = cx.reduce_motion();
            let state = state.unwrap_or_else(|| AppearState {
                start: if reduce_motion || self.skip || self.duration.is_zero() {
                    now.checked_sub(self.duration).unwrap_or(now)
                } else {
                    now
                },
            });
            let elapsed = now.saturating_duration_since(state.start);
            let done = reduce_motion || self.duration.is_zero() || elapsed >= self.duration;
            let progress = if done {
                1.0
            } else {
                elapsed.as_secs_f32() / self.duration.as_secs_f32()
            };
            if !done {
                window.request_animation_frame();
            }
            let amount = ease(progress);
            let mut element = self
                .element
                .take()
                .expect("an appear element is laid out once");
            if amount < 1.0 {
                element = element.opacity(amount);
            }
            let offset = if self.from == Side::None {
                Point::default()
            } else {
                self.from.offset(self.distance * (1.0 - amount))
            };
            let mut child = element.into_any_element();
            let layout_id = child.request_layout(window, cx);
            ((layout_id, (child, offset)), state)
        })
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: gpui::Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (child, offset) = request_layout;
        if *offset == Point::default() {
            let _ = child.prepaint(window, cx);
        } else {
            let _ = window.with_element_offset(*offset, |window| child.prepaint(window, cx));
        }
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: gpui::Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        request_layout.0.paint(window, cx);
    }
}

/// Holds a thing an owner shows and closes, keeping it for [`CLOSE`] while
/// it fades out.
///
/// Call [`Leave::show`] with the thing to show, and [`Leave::close`] when it
/// closes. The close takes effect at once: `is_open` is false and the owner's
/// builder is told it is not open, so clicks, hover and focus are dropped from
/// the first instant. The value stays available for one [`CLOSE`] while it
/// fades, then is dropped and the owner is notified once. Showing again during
/// the fade cancels the drop and comes back from where the fade is.
pub struct Leave<T> {
    value: Option<T>,
    open: bool,
    distance: f32,
    open_from: Option<Side>,
    open_distance: f32,
    open_duration: Duration,
    skip_open: bool,
    expired: Rc<Cell<bool>>,
    closing: Option<Task<()>>,
}

impl<T> Default for Leave<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Leave<T> {
    /// Creates an empty holder.
    pub fn new() -> Self {
        Self {
            value: None,
            open: false,
            distance: DEFAULT_SLIDE_DISTANCE,
            open_from: None,
            open_distance: DEFAULT_SLIDE_DISTANCE,
            open_duration: Duration::ZERO,
            skip_open: false,
            expired: Rc::new(Cell::new(false)),
            closing: None,
        }
    }

    /// Sets how many pixels the thing slides as it leaves. Defaults to 8.
    pub fn distance(mut self, distance: f32) -> Self {
        self.distance = distance;
        self
    }

    /// Makes the thing fade and slide in from the side passed to [`Leave::draw`]
    /// when it first shows, moving `distance` pixels over `duration`. Without
    /// this it appears at rest.
    pub fn appear(mut self, distance: f32, duration: Duration) -> Self {
        self.open_distance = distance;
        self.open_duration = duration;
        self
    }

    /// Makes the thing fade and slide in from `from` when it first shows, while
    /// leaving toward the side passed to [`Leave::draw`].
    pub fn appearing(mut self, from: Side, distance: f32, duration: Duration) -> Self {
        self.open_from = Some(from);
        self.open_distance = distance;
        self.open_duration = duration;
        self
    }

    /// Makes the next showing of the thing stand in its end state at once.
    pub fn skip_next_appear(&mut self) {
        self.skip_open = true;
    }

    /// Shows `value` at once, replacing any value already held and coming back
    /// from a fade that was in progress.
    pub fn show(&mut self, value: T) {
        self.closing.take();
        self.expired.set(false);
        self.open = true;
        self.value = Some(value);
    }

    /// Closes the thing at once, keeping its value for [`CLOSE`] to fade out.
    ///
    /// With reduced motion the value is dropped at once. Closing an already
    /// closed holder does nothing.
    pub fn close<V: 'static>(&mut self, cx: &mut Context<V>) {
        if !self.open {
            return;
        }
        self.open = false;
        if cx.reduce_motion() {
            self.closing.take();
            self.expired.set(false);
            self.value = None;
            cx.notify();
            return;
        }
        let expired = self.expired.clone();
        self.closing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOSE).await;
            let _ = this.update(cx, |_, cx| {
                expired.set(true);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Whether the thing is open now. It is false from the instant it starts
    /// leaving.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The thing shown, while it is open.
    pub fn get(&self) -> Option<&T> {
        if self.open { self.value.as_ref() } else { None }
    }

    /// The thing shown, while it is open, to change in place.
    pub fn get_mut(&mut self) -> Option<&mut T> {
        if self.open { self.value.as_mut() } else { None }
    }

    /// Whether the thing is still drawn only to fade out.
    pub fn is_leaving(&self) -> bool {
        self.value.is_some() && !self.open
    }

    /// Draws the held value with `id`, fading and sliding toward `side` while
    /// it leaves.
    ///
    /// `build` receives the value and whether it is still open. While it is
    /// leaving it takes no clicks and shows no hover; build it without
    /// interactive handlers or tab stops when the open flag is false.
    pub fn draw<E: Styled + IntoElement + 'static>(
        &mut self,
        id: impl Into<ElementId>,
        side: Side,
        build: impl FnOnce(&T, bool) -> E,
    ) -> Option<LeaveView<E>> {
        self.expire();
        let open = self.open;
        let value = self.value.as_ref()?;
        let child = build(value, open);
        let skip_open = std::mem::take(&mut self.skip_open);
        Some(LeaveView {
            id: id.into(),
            child: Some(child),
            open,
            side,
            distance: self.distance,
            open_from: self.open_from,
            open_distance: self.open_distance,
            open_duration: self.open_duration,
            skip_open,
        })
    }

    /// Drops the value when its fade has ended.
    fn expire(&mut self) {
        if self.expired.replace(false) {
            self.value = None;
            self.closing.take();
        }
    }
}

/// The element drawn by [`Leave::draw`] for a thing that is open or leaving.
#[doc(hidden)]
pub struct LeaveView<E> {
    id: ElementId,
    child: Option<E>,
    open: bool,
    side: Side,
    distance: f32,
    open_from: Option<Side>,
    open_distance: f32,
    open_duration: Duration,
    skip_open: bool,
}

const LEAVE_SPRING: SpringConfig = SpringConfig::new(8100.0, 180.0, 1.0);
const LEAVE_EPSILON: f32 = 0.01;

struct LeaveSpringState {
    spring: SpringState,
    target: f32,
    updated_at: Instant,
    opened_at: Instant,
}

impl<E: Styled + IntoElement + 'static> Element for LeaveView<E> {
    type RequestLayoutState = (AnyElement, Point<Pixels>, bool);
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
        let global_id = global_id.expect("a leave view always has an id");
        window.with_element_state::<LeaveSpringState, _>(global_id, |state, window| {
            let now = cx.background_executor().now();
            let target = if self.open { 1.0 } else { 0.0 };
            let reduce_motion = cx.reduce_motion();
            let opening =
                !reduce_motion && self.open && !self.skip_open && !self.open_duration.is_zero();
            let mut state = state.unwrap_or_else(|| LeaveSpringState {
                spring: SpringState {
                    position: 1.0,
                    velocity: 0.0,
                },
                target,
                updated_at: now,
                opened_at: if opening {
                    now
                } else {
                    now.checked_sub(self.open_duration).unwrap_or(now)
                },
            });
            if reduce_motion {
                state.spring = SpringState {
                    position: target,
                    velocity: 0.0,
                };
                state.target = target;
                state.opened_at = now.checked_sub(self.open_duration).unwrap_or(now);
            } else {
                let elapsed = now
                    .saturating_duration_since(state.updated_at)
                    .as_secs_f32();
                if elapsed > 0.0 {
                    state.spring = LEAVE_SPRING.step(state.spring, state.target, elapsed);
                }
                state.target = target;
                if LEAVE_SPRING.is_settled(state.spring, target, LEAVE_EPSILON) {
                    state.spring = SpringState {
                        position: target,
                        velocity: 0.0,
                    };
                } else {
                    window.request_animation_frame();
                }
            }
            state.updated_at = now;
            let open_amount = if reduce_motion || self.open_duration.is_zero() {
                1.0
            } else {
                let elapsed = now.saturating_duration_since(state.opened_at);
                if elapsed >= self.open_duration {
                    1.0
                } else {
                    window.request_animation_frame();
                    ease(elapsed.as_secs_f32() / self.open_duration.as_secs_f32())
                }
            };
            let phase = state.spring.position.clamp(0.0, 1.0);
            let opacity = phase * open_amount;
            let mut element = self.child.take().expect("a leave view is laid out once");
            if opacity < 1.0 {
                element = element.opacity(opacity);
            }
            let mut offset = Point::default();
            if self.side != Side::None && phase < 1.0 {
                offset += self.side.offset(self.distance * (1.0 - phase));
            }
            let open_from = self.open_from.unwrap_or(self.side);
            if open_from != Side::None && open_amount < 1.0 {
                offset += open_from.offset(self.open_distance * (1.0 - open_amount));
            }
            let mut child = element.into_any_element();
            let layout_id = child.request_layout(window, cx);
            ((layout_id, (child, offset, self.open)), state)
        })
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (child, offset, open) = request_layout;
        if *offset == Point::default() {
            let _ = child.prepaint(window, cx);
        } else {
            let _ = window.with_element_offset(*offset, |window| child.prepaint(window, cx));
        }
        if !*open {
            window.insert_hitbox(bounds + *offset, HitboxBehavior::BlockMouse);
        }
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        request_layout.0.paint(window, cx);
    }
}

/// Where the container stood and how far it was scrolled on the last frame,
/// shared between the frame and the children gliding inside it.
#[derive(Clone, Default)]
struct SpaceState {
    origin: Point<Pixels>,
    scroll: Point<Pixels>,
    mask: Option<ContentMask<Pixels>>,
}

/// The container whose places a child glides inside.
///
/// Make one per scrolling container or column, wrap the container in
/// [`GlideSpace::frame`] with its scroll offset, and give the same space to
/// every child that should glide inside it. Places are counted relative to
/// this container without its scroll, so scrolling, moving or resizing the
/// container never starts a glide.
#[derive(Clone, Default)]
pub struct GlideSpace {
    state: Rc<RefCell<SpaceState>>,
}

impl GlideSpace {
    /// Creates a space with no container yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Wraps the container so the space learns its origin and `scroll` offset
    /// each frame.
    pub fn frame<E: IntoElement>(&self, scroll: Point<Pixels>, child: E) -> GlideFrame<E> {
        GlideFrame {
            space: self.clone(),
            scroll,
            child: Some(child),
        }
    }

    /// Wraps `child` so it glides when its place inside this space changes
    /// since the last frame. `key` must be stable for that child.
    pub fn glide<E: IntoElement + 'static>(&self, key: impl Into<ElementId>, child: E) -> Glide<E> {
        Glide::new(self.clone(), key.into(), child)
    }

    /// The place of a box in the container, counted from the container's
    /// origin without its scroll.
    pub fn place(&self, bounds: Bounds<Pixels>) -> Point<Pixels> {
        let space = self.state.borrow();
        point(
            bounds.origin.x - space.origin.x - space.scroll.x,
            bounds.origin.y - space.origin.y - space.scroll.y,
        )
    }

    /// The clipping put on the container by what holds it, for a child that
    /// started outside it and glides home across another container's edges.
    fn mask(&self) -> Option<ContentMask<Pixels>> {
        self.state.borrow().mask
    }
}

/// The container element made by [`GlideSpace::frame`].
#[doc(hidden)]
pub struct GlideFrame<E> {
    space: GlideSpace,
    scroll: Point<Pixels>,
    child: Option<E>,
}

impl<E: IntoElement + 'static> Element for GlideFrame<E> {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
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
            .expect("a glide frame is laid out once")
            .into_any_element();
        let layout_id = child.request_layout(window, cx);
        (layout_id, child)
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        *self.space.state.borrow_mut() = SpaceState {
            origin: bounds.origin,
            scroll: self.scroll,
            mask: Some(window.content_mask()),
        };
        let _ = child.prepaint(window, cx);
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

const GLIDE_SPRING: SpringConfig = SpringConfig::new(2025.0, 90.0, 1.0);
const GLIDE_EPSILON: f32 = 0.5;

struct GlideState {
    x: SpringState,
    y: SpringState,
    target_x: f32,
    target_y: f32,
    updated_at: Instant,
    viewport_width: f32,
    viewport_height: f32,
    /// Whether the child is on its way home from outside the container.
    from_outside: bool,
}

/// Moves a child from its old place to its new place when its place changes.
///
/// The child keeps its final size in the layout from the first frame, so its
/// neighbours take their final places at once. It is drawn above its
/// neighbours while moving and is painted at its final place once still.
/// A child that is new, was not drawn on the last frame, or whose container
/// was resized does not move. While it glides, a new place continues from
/// where it is seen. Give it a [`Glide::ground`] colour so words in the
/// moving child do not lie over the words of the child beneath it, and mark
/// the child the person acted on with [`Glide::on_top`] so it stays above the
/// other moving children.
pub struct Glide<E> {
    id: ElementId,
    space: GlideSpace,
    child: Option<E>,
    skip: bool,
    ground: Option<Hsla>,
    ground_radius: Pixels,
    on_top: bool,
    from: Option<Point<Pixels>>,
}

const GLIDE_UNDER_PRIORITY: usize = 0;
const GLIDE_TOP_PRIORITY: usize = 1;

impl<E: IntoElement + 'static> Glide<E> {
    fn new(space: GlideSpace, id: ElementId, child: E) -> Self {
        Self {
            id,
            space,
            child: Some(child),
            skip: false,
            ground: None,
            ground_radius: Pixels::ZERO,
            on_top: false,
            from: None,
        }
    }

    /// Turns the glide off for this frame and places the child at its new
    /// place at once. Use this when everything changes at once, such as
    /// another list or a new sort of the whole list.
    pub fn skip(mut self, skip: bool) -> Self {
        self.skip = skip;
        self
    }

    /// Paints `color` behind the child only while it moves, and nothing at
    /// rest. The ground is square unless [`Glide::ground_radius`] is given.
    pub fn ground(mut self, color: Hsla) -> Self {
        self.ground = Some(color);
        self
    }

    /// Sets the corner radius of the moving ground. Defaults to square.
    pub fn ground_radius(mut self, radius: Pixels) -> Self {
        self.ground_radius = radius;
        self
    }

    /// Puts this child above the other children that are gliding at the same
    /// time. Mark the row the person acted on; the others stay under it.
    pub fn on_top(mut self, on_top: bool) -> Self {
        self.on_top = on_top;
        self
    }

    /// Tells a child drawn again after being gone where its top left corner
    /// was last seen, in the window, so it glides home from there when it has
    /// no move of its own yet. The point is ignored once the child moves.
    pub fn from(mut self, origin: Point<Pixels>) -> Self {
        self.from = Some(origin);
        self
    }
}

struct GlideBody {
    child: Option<AnyElement>,
    ground: Option<Hsla>,
    ground_radius: Pixels,
    moving: Rc<Cell<bool>>,
}

impl Element for GlideBody {
    type RequestLayoutState = Option<AnyElement>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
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
        let mut child = self.child.take().expect("a glide body is laid out once");
        let layout_id = child.request_layout(window, cx);
        (layout_id, Some(child))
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
        let _ = child
            .as_mut()
            .expect("a glide child is laid out once")
            .prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.moving.get()
            && let Some(color) = self.ground
        {
            let radii = Corners::all(self.ground_radius).clamp_radii_for_quad_size(bounds.size);
            window.paint_quad(quad(
                bounds,
                radii,
                color,
                Edges::<Pixels>::default(),
                transparent_black(),
                BorderStyle::default(),
            ));
        }
        child
            .as_mut()
            .expect("a glide child is laid out once")
            .paint(window, cx);
    }
}

impl<E: IntoElement + 'static> Element for Glide<E> {
    type RequestLayoutState = (Option<AnyElement>, Rc<Cell<bool>>);
    type PrepaintState = Option<AnyElement>;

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
        let moving = Rc::new(Cell::new(false));
        let mut body = GlideBody {
            child: Some(
                self.child
                    .take()
                    .expect("a glide is laid out once")
                    .into_any_element(),
            ),
            ground: self.ground,
            ground_radius: self.ground_radius,
            moving: moving.clone(),
        }
        .into_any_element();
        let layout_id = body.request_layout(window, cx);
        (layout_id, (Some(body), moving))
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let global_id = global_id.expect("a glide always has an id");
        let (body, moving) = request_layout;
        let mut body = body.take().expect("a glide body is laid out once");
        window.with_element_state::<GlideState, _>(global_id, |state, window| {
            let now = cx.background_executor().now();
            let viewport = window.viewport_size();
            let viewport_width = viewport.width.as_f32();
            let viewport_height = viewport.height.as_f32();
            let target = self.space.place(bounds);
            let target_x = target.x.as_f32();
            let target_y = target.y.as_f32();
            let fresh = state.is_none();
            let start = if fresh {
                self.from.map(|origin| target + (origin - bounds.origin))
            } else {
                None
            };
            let from_outside = start.is_some();
            let start = start.unwrap_or(target);
            let mut state = state.unwrap_or(GlideState {
                x: SpringState {
                    position: start.x.as_f32(),
                    velocity: 0.0,
                },
                y: SpringState {
                    position: start.y.as_f32(),
                    velocity: 0.0,
                },
                target_x,
                target_y,
                updated_at: now,
                viewport_width,
                viewport_height,
                from_outside,
            });
            let elapsed = now
                .saturating_duration_since(state.updated_at)
                .as_secs_f32();
            if elapsed > 0.0 {
                state.x = GLIDE_SPRING.step(state.x, state.target_x, elapsed);
                state.y = GLIDE_SPRING.step(state.y, state.target_y, elapsed);
            }
            let resized =
                state.viewport_width != viewport_width || state.viewport_height != viewport_height;
            let snap = self.skip || cx.reduce_motion() || resized;
            if snap {
                state.x = SpringState {
                    position: target_x,
                    velocity: 0.0,
                };
                state.y = SpringState {
                    position: target_y,
                    velocity: 0.0,
                };
            }
            state.target_x = target_x;
            state.target_y = target_y;
            if !snap
                && !(GLIDE_SPRING.is_settled(state.x, target_x, GLIDE_EPSILON)
                    && GLIDE_SPRING.is_settled(state.y, target_y, GLIDE_EPSILON))
            {
                window.request_animation_frame();
            } else {
                state.x = SpringState {
                    position: target_x,
                    velocity: 0.0,
                };
                state.y = SpringState {
                    position: target_y,
                    velocity: 0.0,
                };
            }
            state.from_outside &= state.x.position != target_x || state.y.position != target_y;
            state.updated_at = now;
            state.viewport_width = viewport_width;
            state.viewport_height = viewport_height;

            let offset = point(
                px(state.x.position - target_x),
                px(state.y.position - target_y),
            );
            moving.set(offset != Point::default());
            let prepaint = if offset == Point::default() {
                let _ = body.prepaint(window, cx);
                Some(body)
            } else {
                let mask = if state.from_outside {
                    self.space.mask().unwrap_or_else(|| window.content_mask())
                } else {
                    window.content_mask()
                };
                let absolute = window.element_offset() + offset;
                let priority = if self.on_top || state.from_outside {
                    GLIDE_TOP_PRIORITY
                } else {
                    GLIDE_UNDER_PRIORITY
                };
                window.defer_draw(body, absolute, priority, Some(mask));
                None
            };
            (prepaint, state)
        })
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(child) = prepaint {
            child.paint(window, cx);
        }
    }
}

/// One item in a column that makes room for an insertion or a removal.
///
/// This is [`Glide`] used well: each item glides when its place changes, and
/// its content fades in through [`Appear`] when it first appears. It works in
/// plain columns and in fixed-height rows of a `uniform_list`. Pass
/// `fade(false)` for rows that only scrolled into sight, and `fade(true)` for
/// a row that was just inserted.
pub struct Room<E> {
    space: GlideSpace,
    key: ElementId,
    child: E,
    fade: bool,
    from: Side,
    distance: f32,
}

impl<E: Styled + IntoElement + 'static> Room<E> {
    /// Makes an item with a stable `key` inside `space`.
    pub fn new(space: &GlideSpace, key: impl Into<ElementId>, child: E) -> Self {
        Self {
            space: space.clone(),
            key: key.into(),
            child,
            fade: true,
            from: Side::None,
            distance: DEFAULT_SLIDE_DISTANCE,
        }
    }

    /// Sets whether a newly seen item fades in. Turn it off when the row only
    /// came into sight by scrolling.
    pub fn fade(mut self, fade: bool) -> Self {
        self.fade = fade;
        self
    }

    /// Sets the side the new item slides in from while it fades.
    pub fn from(mut self, from: Side) -> Self {
        self.from = from;
        self
    }

    /// Sets how many pixels the new item slides in. Defaults to 8.
    pub fn distance(mut self, distance: f32) -> Self {
        self.distance = distance;
        self
    }
}

impl<E: Styled + IntoElement + 'static> IntoElement for Room<E> {
    type Element = Glide<Appear<E>>;

    fn into_element(self) -> Self::Element {
        let Room {
            space,
            key,
            child,
            fade,
            from,
            distance,
        } = self;
        let content = Appear::new("room-appear", child)
            .from(from)
            .distance(distance)
            .duration(QUICK)
            .skip(!fade);
        space.glide(key, content)
    }
}

/// Paints a pale colour behind a new element and lets it calm to nothing over
/// [`LIT`].
///
/// `color` is the caller's colour, and `id` is the element's stable id. The
/// colour stays at full strength for the first third of [`LIT`], then fades
/// evenly to nothing by the end, redrawing at most thirty times a second. It
/// leaves the element exactly as it was once [`LIT`] has passed. With reduced
/// motion the colour is never painted. `element` must be a styled element,
/// such as a `div`.
pub struct Lit<E> {
    id: ElementId,
    color: Hsla,
    element: E,
}

impl<E: Styled + IntoElement + 'static> Lit<E> {
    /// Marks `element` as new with `color`, using `id` to remember the moment
    /// it appeared.
    pub fn new(id: impl Into<ElementId>, color: Hsla, element: E) -> Self {
        Self {
            id: id.into(),
            color,
            element,
        }
    }
}

impl<E: Styled + IntoElement + 'static> IntoElement for Lit<E> {
    type Element = AnimationElement<E>;

    fn into_element(self) -> Self::Element {
        let Lit { id, color, element } = self;
        let hold = LIT / 3;
        let animations = vec![
            Animation::new(hold).with_steps(1),
            Animation::new(LIT - hold).with_max_fps(30.0),
        ];
        element.with_animations(id, animations, move |element, index, amount| {
            if index == 0 {
                element.bg(color)
            } else if amount >= 1.0 {
                element
            } else {
                element.bg(color.opacity(1.0 - amount))
            }
        })
    }
}

/// Text of a number that runs from the value shown to a new value over
/// [`COUNT`].
///
/// The caller gives the value and how to write it, so money, percent and plain
/// counts all work; the last text is written with the exact value given. Style
/// it through the text style around it, as it inherits size and colour and
/// turns on equal-width figures so digits do not jiggle. If the value changes
/// while it is running, it goes on from the value shown.
pub struct Count {
    id: ElementId,
    value: f64,
    write: Rc<dyn Fn(f64) -> String>,
}

impl Count {
    /// Makes a count of `value` that writes each shown value with `write`.
    pub fn new(
        id: impl Into<ElementId>,
        value: f64,
        write: impl Fn(f64) -> String + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            value,
            write: Rc::new(write),
        }
    }
}

struct CountState {
    from: f64,
    to: f64,
    start: Instant,
}

impl CountState {
    fn shown(&self, now: Instant) -> (f64, bool) {
        if self.from == self.to {
            return (self.to, true);
        }
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= COUNT {
            return (self.to, true);
        }
        let progress = elapsed.as_secs_f32() / COUNT.as_secs_f32();
        let amount = ease(progress) as f64;
        (self.from + (self.to - self.from) * amount, false)
    }
}

impl Element for Count {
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
        let global_id = global_id.expect("a count always has an id");
        window.with_element_state::<CountState, _>(global_id, |state, window| {
            let now = cx.background_executor().now();
            let mut state = state.unwrap_or(CountState {
                from: self.value,
                to: self.value,
                start: now,
            });
            if cx.reduce_motion() {
                state.from = self.value;
                state.to = self.value;
                state.start = now;
            } else if self.value != state.to {
                let (shown, _) = state.shown(now);
                state.from = shown;
                state.to = self.value;
                state.start = now;
            }
            let (shown, done) = state.shown(now);
            if !done {
                window.request_animation_frame();
            }
            let text: SharedString = (self.write)(if done { self.value } else { shown }).into();
            let mut element = div()
                .font_features(ui_font_features())
                .child(text)
                .into_any_element();
            let layout_id = element.request_layout(window, cx);
            ((layout_id, element), state)
        })
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        element: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let _ = element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        element: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
    }
}

/// Moves a chart's values from the values shown to new ones over [`COUNT`].
///
/// A chart with bars or a line asks for the values at a moment (the app clock
/// from `cx.background_executor().now()`) and draws those. Each value moves
/// from its old value to its new one, and values with no old counterpart grow
/// from zero. If new values arrive while moving, the move continues from the
/// values shown at that moment without a jump. The helper is plain arithmetic:
/// request animation frames while it is moving.
pub struct ChartSlide {
    from: Vec<f64>,
    to: Vec<f64>,
    start: Instant,
    moving: bool,
}

impl ChartSlide {
    /// Starts at rest showing `values`.
    pub fn new(values: &[f64]) -> Self {
        Self {
            from: Vec::new(),
            to: values.to_vec(),
            start: Instant::now(),
            moving: false,
        }
    }

    /// Starts moving to `values` from what is shown at `now`. Returns whether
    /// it is moving. With `reduce_motion` it jumps to `values` at once.
    pub fn set(&mut self, values: &[f64], now: Instant, reduce_motion: bool) -> bool {
        if reduce_motion {
            self.from = values.to_vec();
            self.to = values.to_vec();
            self.start = now;
            self.moving = false;
            return false;
        }
        let current = self.values(now);
        self.moving = current.len() != values.len()
            || current
                .iter()
                .zip(values)
                .any(|(shown, new)| shown.to_bits() != new.to_bits());
        if self.moving {
            self.from = current;
            self.to = values.to_vec();
            self.start = now;
        } else {
            self.to = values.to_vec();
        }
        self.moving
    }

    /// The share, from 0 to 1, of the way from the old values to the new ones
    /// at `now`.
    pub fn share(&self, now: Instant) -> f32 {
        if !self.moving {
            return 1.0;
        }
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= COUNT {
            return 1.0;
        }
        ease(elapsed.as_secs_f32() / COUNT.as_secs_f32())
    }

    /// Each value shown at `now`.
    pub fn values(&self, now: Instant) -> Vec<f64> {
        if !self.moving {
            return self.to.clone();
        }
        let share = self.share(now);
        if share >= 1.0 {
            return self.to.clone();
        }
        let share = share as f64;
        self.to
            .iter()
            .enumerate()
            .map(|(index, &to)| {
                let from = self.from.get(index).copied().unwrap_or(0.0);
                from + (to - from) * share
            })
            .collect()
    }

    /// Whether the values are still moving at `now`.
    pub fn moving(&self, now: Instant) -> bool {
        self.moving && self.share(now) < 1.0
    }
}

/// One number that moves to a new value with the glide spring.
///
/// Call [`GlideValue::new`] with the value at rest, [`GlideValue::set`] at a
/// moment, and [`GlideValue::value`] each frame. A new target goes on from the
/// value and speed shown. With `reduce_motion` it jumps to the value at once.
#[derive(Clone, Copy, Debug)]
pub struct GlideValue {
    spring: SpringState,
    target: f32,
    updated_at: Option<Instant>,
}

impl GlideValue {
    /// Starts at rest showing `value`.
    pub fn new(value: f32) -> Self {
        Self {
            spring: SpringState {
                position: value,
                velocity: 0.0,
            },
            target: value,
            updated_at: None,
        }
    }

    /// Moves toward `value` at `now`, returning whether it is still moving.
    /// The first call stands at `value` at once.
    pub fn set(&mut self, value: f32, now: Instant, reduce_motion: bool) -> bool {
        if let Some(updated_at) = self.updated_at {
            let elapsed = now.saturating_duration_since(updated_at).as_secs_f32();
            if elapsed > 0.0 {
                self.spring = GLIDE_SPRING.step(self.spring, self.target, elapsed);
            }
        }
        let snap = reduce_motion || self.updated_at.is_none();
        if snap {
            self.spring = SpringState {
                position: value,
                velocity: 0.0,
            };
            self.target = value;
        } else {
            self.target = value;
            if GLIDE_SPRING.is_settled(self.spring, value, GLIDE_EPSILON) {
                self.spring = SpringState {
                    position: value,
                    velocity: 0.0,
                };
            }
        }
        self.updated_at = Some(now);
        !GLIDE_SPRING.is_settled(self.spring, self.target, GLIDE_EPSILON)
    }

    /// Stands at `value` at once, without losing the pace of a later move.
    pub fn snap(&mut self, value: f32, now: Instant) {
        self.spring = SpringState {
            position: value,
            velocity: 0.0,
        };
        self.target = value;
        self.updated_at = Some(now);
    }

    /// The value shown now.
    pub fn value(&self) -> f32 {
        self.spring.position
    }

    /// Whether the value is still moving toward its target.
    pub fn moving(&self) -> bool {
        !GLIDE_SPRING.is_settled(self.spring, self.target, GLIDE_EPSILON)
    }
}

/// Moves a colour from the colour shown to a new one over [`OPEN`].
///
/// This is plain arithmetic: call [`Tint::set`] when the colour changes, read
/// [`Tint::color`] at a moment, and request animation frames while
/// [`Tint::moving`] is true. If the target changes while moving, it goes on
/// from the colour shown at that moment. With `reduce_motion` it jumps to the
/// new colour at once. [`Tint::duration`] changes the time it takes.
#[derive(Clone, Copy, Debug)]
pub struct Tint {
    from: Hsla,
    to: Hsla,
    start: Instant,
    duration: Duration,
    moving: bool,
}

impl Tint {
    /// Starts at rest showing `color`.
    pub fn new(color: Hsla) -> Self {
        Self {
            from: color,
            to: color,
            start: Instant::now(),
            duration: OPEN,
            moving: false,
        }
    }

    /// Sets how long the colour takes to move. Defaults to [`OPEN`].
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    /// Starts moving from `color` at rest, without an animation.
    pub fn snap(&mut self, color: Hsla, now: Instant) {
        self.from = color;
        self.to = color;
        self.start = now;
        self.moving = false;
    }

    /// Starts moving to `color` from the colour shown at `now`, and returns
    /// whether it is moving. With `reduce_motion` it jumps to `color` at once.
    pub fn set(&mut self, color: Hsla, now: Instant, reduce_motion: bool) -> bool {
        if reduce_motion {
            self.snap(color, now);
            return false;
        }
        if same_color(self.to, color) && self.moving(now) {
            return true;
        }
        let current = self.color(now);
        if same_color(current, color) {
            self.snap(color, now);
            return false;
        }
        self.from = current;
        self.to = color;
        self.start = now;
        self.moving = true;
        true
    }

    /// The colour shown at `now`.
    pub fn color(&self, now: Instant) -> Hsla {
        if !self.moving {
            return self.to;
        }
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed.is_zero() {
            return self.from;
        }
        if elapsed >= self.duration {
            return self.to;
        }
        if self.duration.is_zero() {
            return self.to;
        }
        let share = ease(elapsed.as_secs_f32() / self.duration.as_secs_f32());
        let from = Rgba::from(self.from);
        let to = Rgba::from(self.to);
        Hsla::from(Rgba {
            r: from.r + (to.r - from.r) * share,
            g: from.g + (to.g - from.g) * share,
            b: from.b + (to.b - from.b) * share,
            a: from.a + (to.a - from.a) * share,
        })
    }

    /// Whether the colour is still moving at `now`.
    pub fn moving(&self, now: Instant) -> bool {
        self.moving && now.saturating_duration_since(self.start) < self.duration
    }
}

fn same_color(a: Hsla, b: Hsla) -> bool {
    a.h.to_bits() == b.h.to_bits()
        && a.s.to_bits() == b.s.to_bits()
        && a.l.to_bits() == b.l.to_bits()
        && a.a.to_bits() == b.a.to_bits()
}

/// A share from 0 to 1 that moves to a new value over [`QUICK`], for something that comes and
/// goes in place.
///
/// This is plain arithmetic, as [`Tint`] is for a colour: request animation frames while
/// [`Fade::set`] says it is moving.
#[derive(Clone, Copy, Debug)]
pub struct Fade {
    from: f32,
    to: f32,
    start: Option<Instant>,
    duration: Duration,
}

impl Fade {
    /// Starts at rest showing `value`.
    pub fn new(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            start: None,
            duration: QUICK,
        }
    }

    /// Sets how long a move takes. Defaults to [`QUICK`].
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    /// Moves toward `value` from what is shown at `now`, and returns whether it is moving.
    /// With `still` it stands at `value` at once.
    pub fn set(&mut self, value: f32, now: Instant, still: bool) -> bool {
        if still {
            (self.from, self.to, self.start) = (value, value, None);
        } else if self.to != value {
            (self.from, self.to, self.start) = (self.value(now), value, Some(now));
        }
        self.moving(now)
    }

    /// The share shown at `now`.
    pub fn value(&self, now: Instant) -> f32 {
        let Some(start) = self.start.filter(|_| self.moving(now)) else {
            return self.to;
        };
        let elapsed = now.saturating_duration_since(start).as_secs_f32();
        self.from + (self.to - self.from) * ease(elapsed / self.duration.as_secs_f32())
    }

    /// Whether the share is still moving at `now`.
    pub fn moving(&self, now: Instant) -> bool {
        self.start
            .is_some_and(|start| now.saturating_duration_since(start) < self.duration)
    }
}

/// Gives a control by one pixel while the mouse is held down on it.
///
/// The shift is immediate, with no animation frames, and moves only this
/// control's painting: its layout size and its neighbours stay still. `id`
/// must be stable and unique for the control.
pub struct Press {
    id: ElementId,
    child: Option<AnyElement>,
}

impl Press {
    /// Wraps `child` with `id` so it gives while held down.
    pub fn new(id: impl Into<ElementId>, child: impl IntoElement + 'static) -> Self {
        Self {
            id: id.into(),
            child: Some(child.into_any_element()),
        }
    }
}

#[derive(Default)]
struct PressState {
    pressed: Rc<Cell<bool>>,
}

impl Element for Press {
    type RequestLayoutState = Option<AnyElement>;
    type PrepaintState = (AnyElement, Rc<Cell<bool>>, Bounds<Pixels>);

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
        let mut child = self.child.take().expect("a press is laid out once");
        let layout_id = child.request_layout(window, cx);
        (layout_id, Some(child))
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let global_id = global_id.expect("a press always has an id");
        let pressed = window.with_element_state::<PressState, _>(global_id, |state, _| {
            let state = state.unwrap_or_default();
            (state.pressed.clone(), state)
        });
        let mut child = request_layout
            .take()
            .expect("a press child is laid out once");
        if pressed.get() {
            let offset = point(px(0.0), px(1.0));
            let _ = window.with_element_offset(offset, |window| child.prepaint(window, cx));
        } else {
            let _ = child.prepaint(window, cx);
        }
        (child, pressed, bounds)
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        (child, pressed, bounds): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let down_state = pressed.clone();
        let hit_bounds = *bounds;
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _cx| {
            if phase == DispatchPhase::Capture
                && event.button == MouseButton::Left
                && hit_bounds.contains(&event.position)
                && !down_state.replace(true)
            {
                window.refresh();
            }
        });
        let up_state = pressed.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _cx| {
            if phase == DispatchPhase::Capture
                && event.button == MouseButton::Left
                && up_state.replace(false)
            {
                window.refresh();
            }
        });
        child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_slide_starts_exactly_where_it_is_and_ends_exact() {
        let t0 = Instant::now();
        let mut slide = ChartSlide::new(&[10.0, 20.0]);
        assert!(!slide.moving(t0));
        assert_eq!(slide.values(t0), vec![10.0, 20.0]);

        assert!(slide.set(&[20.0, 0.0], t0, false));
        assert_eq!(slide.values(t0), vec![10.0, 20.0]);
        let middle = slide.values(t0 + Duration::from_millis(80));
        assert!(middle[0] > 10.0 && middle[0] < 20.0);
        assert!(middle[1] < 20.0 && middle[1] > 0.0);
        assert_eq!(slide.values(t0 + COUNT), vec![20.0, 0.0]);
        assert!(!slide.moving(t0 + COUNT));

        let t1 = t0 + Duration::from_millis(100);
        let before = slide.values(t1);
        assert!(slide.set(&[30.0, 10.0], t1, false));
        assert_eq!(slide.values(t1), before);
        assert_eq!(slide.values(t1 + COUNT), vec![30.0, 10.0]);
        assert!(!slide.set(&[5.0, 5.0], t1, true));
        assert_eq!(slide.values(t1), vec![5.0, 5.0]);
        assert!(!slide.moving(t1));
    }

    #[test]
    fn tint_moves_from_where_it_is_and_ends_exact() {
        let t0 = Instant::now();
        let blue: Hsla = gpui::rgb(0x2e6199).into();
        let ink: Hsla = gpui::rgb(0x222a34).into();
        let mut tint = Tint::new(blue);
        assert_eq!(tint.color(t0), blue);
        assert!(tint.set(ink, t0, false));
        let mid = tint.color(t0 + Duration::from_millis(60));
        let (from, to) = (Rgba::from(blue), Rgba::from(ink));
        assert_ne!(mid, blue);
        assert_ne!(mid, ink);
        assert!(mid.to_rgb().g > from.g.min(to.g));
        assert_eq!(tint.color(t0 + OPEN), ink);
        assert!(!tint.moving(t0 + OPEN));

        let t1 = t0 + Duration::from_millis(60);
        let shown = tint.color(t1);
        assert!(tint.set(blue, t1, false));
        assert_eq!(tint.color(t1), shown);
        assert_eq!(tint.color(t1 + OPEN), blue);
        assert!(!tint.set(ink, t1, true));
        assert_eq!(tint.color(t1), ink);
    }

    #[test]
    fn ease_has_exact_ends_and_rises_fast_then_slows() {
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        assert!(ease(0.2) > 0.6);
        let mut previous = 0.0;
        for step in 1..=100 {
            let value = ease(step as f32 / 100.0);
            assert!(value >= previous, "ease must not fall back at {step}");
            previous = value;
        }
    }
}
