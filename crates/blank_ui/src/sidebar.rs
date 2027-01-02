//! The sidebar at the left of a window: the places with what waits there, the lists and pages
//! under their groups, and Settings. What it shows is given to it, and it says what is pressed.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;

use blank_theme::{ActiveTheme, ThemeColors};
use gpui::{
    AnyElement, App, Bounds, Context, Div, ElementId, EventEmitter, FocusHandle, FontWeight,
    IntoElement, KeyBinding, MouseButton, NoAction, Pixels, Render, ScrollHandle, SharedString,
    Stateful, Transformation, Window, WindowControlArea, canvas, div, point, prelude::*, px,
    radians, svg,
};

use crate::charts::{BODY, ChartText, META, text_width};
use crate::motion::{Fade, GLIDE, GlideValue};
use crate::sizes::{
    CORNER_CONTAINER, CORNER_CONTROL, CORNER_MARK, SIDEBAR_IN_PANE_WIDTH, SIDEBAR_WIDTH,
    STRIP_HEIGHT,
};
use crate::{Button, Logo, RunningRing, TextStyles, TooltipExt, icons};

use drag::{Held, Slot};

mod drag;
mod note;
mod strip;

pub use note::SidebarNote;
pub use strip::logo_strip;

/// The height of the logo: 18 px, so each cell of the mark is 3 px.
const LOGO_HEIGHT: f32 = 18.0;
/// The height of a row.
const ROW: f32 = 26.0;
/// How far the rows stand from the sides.
const SIDE: f32 = 8.0;
/// How large the icon of a place is.
const ICON: f32 = 15.0;
/// The line inside a row that shows where the keyboard is.
const RING: f32 = 2.0;
/// The height of a group's name with the room over and under it. The first has less over it.
const HEADING: f32 = 30.0;
const FIRST_HEADING: f32 = 25.0;
/// The room over the last row.
const OVER_LAST: f32 = 6.0;
/// The room over rows that belong to no group.
const NO_HEADING: f32 = 14.0;

/// One place in the sidebar.
#[derive(Clone, Debug, PartialEq)]
pub struct SidebarRow {
    key: SharedString,
    name: SharedString,
    icon: Option<&'static [u8]>,
    count: Option<SharedString>,
    waits: bool,
}

impl SidebarRow {
    /// Creates a row. The sidebar names it by `key`, which no other row has.
    pub fn new(key: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            icon: None,
            count: None,
            waits: false,
        }
    }

    /// The icon before the name.
    pub fn icon(mut self, icon: &'static [u8]) -> Self {
        self.icon = Some(icon);
        self
    }

    /// How many there are, in grey at the right.
    pub fn count(mut self, count: impl Into<SharedString>) -> Self {
        self.count = Some(count.into());
        self
    }

    /// How many wait for somebody, in blue at the right.
    pub fn waiting(mut self, count: impl Into<SharedString>) -> Self {
        self.waits = true;
        self.count(count)
    }
}

/// Rows under one name. Those that belong to no group have none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SidebarGroup {
    pub name: Option<SharedString>,
    pub rows: Vec<SidebarRow>,
}

/// Everything the sidebar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SidebarContent {
    /// The rows at the top, which always stand there.
    pub places: Vec<SidebarRow>,
    /// The lists and pages. They scroll when there are many.
    pub groups: Vec<SidebarGroup>,
    /// Whether this person may move lists and pages.
    pub movable: bool,
    /// Whether more rows are on their way, under the others.
    pub coming: bool,
    /// What the window has to say, over the last row.
    pub note: Option<SidebarNote>,
    /// The row at the bottom.
    pub last: Option<SidebarRow>,
    /// The key of the row whose place is open.
    pub open: Option<SharedString>,
}

/// Where a sidebar stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Ground {
    /// At the left of a window.
    #[default]
    Window,
    /// Inside a pane that shows a workspace as it will be.
    Pane,
    /// Inside such a pane, where nothing can be pressed yet.
    Drawing,
}

/// What somebody did in the sidebar.
#[derive(Clone, Debug, PartialEq)]
pub enum SidebarEvent {
    /// The row with this key was pressed.
    Opened(SharedString),
    /// The button that hides the sidebar was pressed.
    Hidden,
    /// The button that shows it again was pressed.
    Shown,
    /// The note, or the button beside it, was pressed.
    NotePressed,
    /// A list or page was dragged into this group, in front of another row of it or to its
    /// end.
    Moved {
        what: SharedString,
        group: Option<SharedString>,
        before: Option<SharedString>,
    },
    /// A group was folded or opened. These are folded now.
    Folded(BTreeSet<SharedString>),
}

/// The mark behind the row of the open place. It glides from row to row in one part of the
/// sidebar, and comes and goes where the open place is in another part.
struct OpenMark {
    at: Option<SharedString>,
    y: GlideValue,
    seen: Fade,
}

impl Default for OpenMark {
    fn default() -> Self {
        Self {
            at: None,
            y: GlideValue::new(0.0),
            seen: Fade::new(0.0),
        }
    }
}

impl OpenMark {
    /// Puts the mark behind the row `key` at `y`, or takes it away.
    fn draw(
        &mut self,
        row: Option<(SharedString, f32)>,
        still: bool,
        window: &Window,
        cx: &Context<Sidebar>,
    ) -> Option<Div> {
        let now = cx.background_executor().now();
        let still = still || cx.reduce_motion();
        let wanted = if row.is_some() { 1.0 } else { 0.0 };
        let mut moving = false;
        if let Some((key, y)) = row {
            let same = self.at.as_ref() == Some(&key);
            if still || self.seen.value(now) <= 0.0 || same && !self.y.moving() {
                self.y.snap(y, now);
            } else {
                moving = self.y.set(y, now, false);
            }
            self.at = Some(key);
        }
        moving |= self.seen.set(wanted, now, still);
        if moving {
            window.request_animation_frame();
        }
        let seen = self.seen.value(now);
        (seen > 0.0).then(|| {
            div()
                .absolute()
                .left(px(SIDE))
                .right(px(SIDE))
                .top(px(self.y.value()))
                .h(px(ROW))
                .rounded(px(CORNER_CONTROL))
                .bg(cx.theme().colors.band_pick)
                .opacity(seen)
        })
    }
}

/// Registers the sidebar's key bindings (key context "Sidebar"). Call once at start-up.
pub fn bind_sidebar_keys(cx: &mut App) {
    // Enter presses the row that has the keyboard, whatever it does elsewhere in the window.
    cx.bind_keys([KeyBinding::new("enter", NoAction, Some("Sidebar"))]);
}

/// The logo with what stands beside it.
fn brand(colors: ThemeColors) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(Logo::new().height(LOGO_HEIGHT))
        .child(div().text_body().text_color(colors.soft).child("(beta)"))
}

/// The row that says more are on their way.
fn coming(colors: ThemeColors) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .h(px(ROW))
        .px(px(SIDE))
        .child(RunningRing::new(11.0))
        .child(
            div()
                .w(px(74.0))
                .h(px(7.0))
                .rounded(px(CORNER_MARK))
                .bg(colors.line),
        )
}

/// The button that hides the sidebar or shows it, as it looks.
fn toggle_button() -> Button {
    Button::new("sidebar-toggle-button", "")
        .quiet()
        .soft()
        .icon_only(icons::PANEL_LEFT)
}

/// Something in the sidebar that can be pressed, also with the keyboard. Its line shows where
/// the keyboard is. A press with the mouse leaves the keyboard where it was.
fn pressable(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    let focus = cx.theme().colors.focus;
    div()
        .id(id)
        .tab_index(0)
        .border(px(RING))
        .border_color(gpui::transparent_black())
        .focus_visible(move |style| style.border_color(focus))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

/// The key of a group's name.
fn group_key(name: &SharedString) -> SharedString {
    format!("sidebar-group:{name}").into()
}

/// Whether the name of a row is cut off.
fn is_cut(row: &SidebarRow, width: f32, window: &Window, cx: &App) -> bool {
    let wide = |words: &str, style: ChartText, weight| {
        let style = ChartText { weight, ..style };
        text_width(window, words, style, cx.theme().colors.ink).as_f32() + SIDE
    };
    let count = row.count.as_ref().map_or(0.0, |count| {
        let bold = if row.waits {
            FontWeight::SEMIBOLD
        } else {
            META.weight
        };
        wide(count, META, bold)
    });
    let icon = row.icon.map_or(0.0, |_| ICON + SIDE);
    let room = width - 1.0 - 4.0 * SIDE;
    wide(&row.name, BODY, FontWeight::MEDIUM) - SIDE + icon + count > room
}

/// The sidebar of one window.
#[derive(Default)]
pub struct Sidebar {
    ground: Ground,
    content: SidebarContent,
    scroll: ScrollHandle,
    /// The names of the groups that are folded.
    folded: BTreeSet<SharedString>,
    /// How far each group that was folded or opened here is open.
    folds: HashMap<SharedString, Fade>,
    /// The marks behind the places, the lists and pages, and the last row.
    marks: [OpenMark; 3],
    /// Whether the mark stands at the open place at once the next time.
    still: bool,
    /// The open place that was brought in sight last.
    in_sight: Option<SharedString>,
    /// The row that is to come in sight the next time.
    revealed: Option<SharedString>,
    /// What has the keyboard for each list, page and group's name, and the one that had it
    /// the last time.
    stops: RefCell<HashMap<SharedString, FocusHandle>>,
    stop: Option<SharedString>,
    /// The row that is dragged, and the places it can go to.
    held: Option<Held>,
    slots: Vec<Slot>,
    /// Where the rows were drawn last.
    drawn: Rc<RefCell<HashMap<SharedString, Bounds<Pixels>>>>,
}

impl EventEmitter<SidebarEvent> for Sidebar {}

impl Sidebar {
    /// The sidebar of a workspace that is shown inside a pane: only its places.
    pub fn in_pane() -> Self {
        Self {
            ground: Ground::Pane,
            ..Self::default()
        }
    }

    /// The same where nothing can be pressed.
    pub fn drawing() -> Self {
        Self {
            ground: Ground::Drawing,
            ..Self::default()
        }
    }

    fn width(&self) -> f32 {
        match self.ground {
            Ground::Window => SIDEBAR_WIDTH,
            Ground::Pane | Ground::Drawing => SIDEBAR_IN_PANE_WIDTH,
        }
    }

    /// Takes what there is to show now.
    pub fn show(&mut self, content: SidebarContent, cx: &mut Context<Self>) {
        if self.content != content {
            self.content = content;
            cx.notify();
        }
    }

    /// Lets the mark stand at the open place at once, for one that was not pressed here.
    pub fn stand_still(&mut self) {
        self.still = true;
    }

    /// Where the row with this key was drawn last.
    pub fn row_bounds(&self, key: &str) -> Option<Bounds<Pixels>> {
        self.drawn.borrow().get(key).copied()
    }

    /// Brings the row with this key in sight. Its group opens when it is folded.
    pub fn reveal(&mut self, key: &SharedString, cx: &mut Context<Self>) {
        let has = |group: &&SidebarGroup| group.rows.iter().any(|row| &row.key == key);
        let group = self.content.groups.iter().find(has);
        let name = group.and_then(|group| group.name.clone());
        if let Some(name) = name.filter(|name| self.folded.contains(name)) {
            self.fold(&name, cx);
            // At once, so that the row stands in its place when the sidebar scrolls to it.
            self.folds.remove(&name);
        }
        self.revealed = Some(key.clone());
        cx.notify();
    }

    /// Scrolls to the row that is to come in sight, and to the open place once after it was
    /// opened. `rows` says how far down each row stands.
    fn bring_in_sight(&mut self, rows: &[(SharedString, f32)], window: &Window) {
        let open = self.content.open.as_ref();
        let at = |key: &SharedString| rows.iter().find(|row| &row.0 == key);
        let open = open.and_then(at);
        if open.is_none() {
            self.in_sight = None;
        }
        let opened = open.filter(|(key, _)| self.in_sight.as_ref() != Some(key));
        let Some((key, y)) = self.revealed.as_ref().and_then(at).or(opened) else {
            self.revealed = None;
            return;
        };
        let high = self.scroll.bounds().size.height.as_f32();
        if high <= 0.0 {
            // Nothing was drawn yet that says how much room there is.
            window.request_animation_frame();
            return;
        }
        if opened.is_some_and(|(open, _)| open == key) {
            self.in_sight = Some(key.clone());
        }
        self.revealed = None;
        let top = -self.scroll.offset().y.as_f32();
        if *y < top || y + ROW > top + high {
            // How far it can scroll is known once it is drawn, and it stops there by itself.
            let top = (y - high / 2.0).max(0.0);
            self.scroll.set_offset(point(px(0.0), px(-top)));
        }
    }

    /// What has the keyboard for the list, page or group's name with this key.
    fn stop(&self, key: &SharedString, cx: &App) -> FocusHandle {
        let mut stops = self.stops.borrow_mut();
        let stop = stops.entry(key.clone());
        stop.or_insert_with(|| cx.focus_handle().tab_stop(true).tab_index(0))
            .clone()
    }

    /// Scrolls just far enough when the keyboard moves to something out of sight.
    fn follow_keyboard(&mut self, rows: &[(SharedString, f32)], window: &Window) {
        let has_it = |key: &SharedString| {
            let stops = self.stops.borrow();
            stops.get(key).is_some_and(|stop| stop.is_focused(window))
        };
        let at = rows.iter().find(|(key, _)| has_it(key));
        let stop = at.map(|(key, _)| key.clone());
        if self.stop == stop {
            return;
        }
        self.stop = stop;
        let Some((_, y)) = at else { return };
        let high = self.scroll.bounds().size.height.as_f32();
        let top = -self.scroll.offset().y.as_f32();
        let to = top.max(y + ROW - high).min(*y).max(0.0);
        if to != top {
            self.scroll.set_offset(point(px(0.0), px(-to)));
        }
    }

    /// Folds these groups and opens all others, at once.
    pub fn set_folded(&mut self, folded: BTreeSet<SharedString>, cx: &mut Context<Self>) {
        self.folded = folded;
        self.folds.clear();
        cx.notify();
    }

    fn fold(&mut self, name: &SharedString, cx: &mut Context<Self>) {
        let open = self.folded.remove(name);
        if !open {
            self.folded.insert(name.clone());
        }
        let now = cx.background_executor().now();
        let (from, to) = if open { (0.0, 1.0) } else { (1.0, 0.0) };
        let fold = self.folds.entry(name.clone());
        fold.or_insert_with(|| Fade::new(from).duration(GLIDE))
            .set(to, now, cx.reduce_motion());
        cx.emit(SidebarEvent::Folded(self.folded.clone()));
        cx.notify();
    }

    /// How far a group is open, from 0 to 1.
    fn share(&self, name: Option<&SharedString>, window: &Window, cx: &Context<Self>) -> f32 {
        let Some(name) = name else {
            return 1.0;
        };
        let now = cx.background_executor().now();
        if let Some(fold) = self.folds.get(name).filter(|fold| fold.moving(now)) {
            window.request_animation_frame();
            return fold.value(now);
        }
        if self.folded.contains(name) { 0.0 } else { 1.0 }
    }

    /// The top: room for the window's own buttons, the button that hides the sidebar, and the
    /// logo. The window is moved by it.
    fn top(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        div()
            .flex_none()
            .window_control_area(WindowControlArea::Drag)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .h(px(STRIP_HEIGHT))
                    .pr(px(SIDE))
                    .child(self.toggle("Hide sidebar", || SidebarEvent::Hidden, cx)),
            )
            .child(
                brand(colors)
                    .h(px(30.0))
                    .pt(px(1.0))
                    .pb(px(10.0))
                    .px(px(16.0)),
            )
    }

    /// The button that hides the sidebar, or shows it again.
    fn toggle(
        &self,
        tooltip: &'static str,
        event: fn() -> SidebarEvent,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        pressable("sidebar-toggle", cx)
            .flex_none()
            .m(px(-RING))
            .rounded(px(CORNER_CONTROL + RING))
            .with_tooltip(tooltip)
            .occlude()
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(event())))
            .child(toggle_button())
    }

    /// Whether the place of this row is open.
    fn is_open(&self, row: &SidebarRow) -> bool {
        self.content.open.as_ref() == Some(&row.key)
    }

    fn row(
        &self,
        row: &SidebarRow,
        listed: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let open = self.is_open(row);
        let soft = if open { colors.soft_on } else { colors.soft };
        let key = row.key.clone();
        let drawing = self.ground == Ground::Drawing;
        let id = row.key.clone();
        let drawn = if drawing {
            div().id(id).px(px(SIDE))
        } else {
            pressable(id, cx)
                .when(listed, |this| this.track_focus(&self.stop(&row.key, cx)))
                .px(px(SIDE - RING))
                .cursor_pointer()
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(SidebarEvent::Opened(key.clone()));
                }))
        };
        let drawn = if listed {
            self.draggable(drawn, row, cx)
        } else {
            drawn
        };
        drawn
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(ROW))
            .rounded(px(CORNER_CONTROL))
            .when(!open && !drawing, |this| {
                this.hover(|style| style.bg(colors.band_over))
            })
            .when(is_cut(row, self.width(), window, cx), |this| {
                this.with_tooltip(row.name.clone())
            })
            .when_some(row.icon, |this, icon| {
                let icon = svg().data(icon).flex_none().size(px(ICON));
                this.child(icon.text_color(soft))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_strong()
                    .text_color(colors.ink)
                    .child(row.name.clone()),
            )
            .when_some(row.count.clone(), |this, count| {
                let count = div().flex_none().text_meta().child(count);
                this.child(if row.waits {
                    count
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.wait)
                } else {
                    count.text_color(soft)
                })
            })
            .when(self.ground == Ground::Window, |this| {
                this.child(self.record(row.key.clone()))
            })
            .into_any_element()
    }

    /// Notes down where the row it lies in was drawn.
    fn record(&self, key: SharedString) -> impl IntoElement {
        let drawn = self.drawn.clone();
        let note = move |bounds, _: &mut Window, _: &mut App| {
            drawn.borrow_mut().insert(key, bounds);
        };
        let at = px(-RING);
        let canvas = canvas(note, |_, _, _, _| {}).absolute();
        canvas.top(at).left(at).right(at).bottom(at)
    }

    /// A group's name. A press on it folds the group or opens it.
    fn heading(
        &self,
        name: &SharedString,
        height: f32,
        share: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let placed = div()
            .flex_none()
            .h(px(height))
            .pt(px(height - 19.0))
            .px(px(SIDE))
            .text_meta()
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.soft);
        if self.ground != Ground::Window {
            let name = div().truncate().child(name.clone());
            return placed.child(name).into_any_element();
        }
        let folded = self.folded.contains(name);
        let key = group_key(name);
        let pressed = name.clone();
        let turned = Transformation::rotate(radians(-FRAC_PI_2 * (1.0 - share)));
        let chevron = svg()
            .data(icons::CHEVRON_DOWN)
            .flex_none()
            .size(px(12.0))
            .text_color(colors.soft)
            .group_hover(key.clone(), |style| style.text_color(colors.ink))
            .with_transformation(turned);
        let name = pressable(key.clone(), cx)
            .track_focus(&self.stop(&key, cx))
            .group(key.clone())
            .m(px(-RING))
            .flex()
            .items_center()
            .gap(px(3.0))
            .cursor_pointer()
            .hover(|style| style.text_color(colors.ink))
            .on_click(cx.listener(move |this, _, _, cx| this.fold(&pressed, cx)))
            .child(div().min_w_0().truncate().child(name.clone()))
            .child(
                div()
                    .flex_none()
                    .when(!folded, |this| {
                        this.opacity(0.0)
                            .group_hover(key, |style| style.opacity(1.0))
                    })
                    .child(chevron),
            );
        placed.child(name).into_any_element()
    }

    /// The groups with their rows, and how far down each row and each name stands. The open
    /// place stays in sight in a group that is folded.
    fn groups(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, Vec<(SharedString, f32)>) {
        let mut shown = Vec::new();
        let mut rows = Vec::new();
        let mut slots = Vec::new();
        let mut y = 0.0;
        for (index, group) in self.content.groups.iter().enumerate() {
            let share = self.share(group.name.as_ref(), window, cx);
            let height = match &group.name {
                Some(_) if index == 0 => FIRST_HEADING,
                Some(_) => HEADING,
                None => NO_HEADING,
            };
            shown.push(match &group.name {
                Some(name) => self.heading(name, height, share, cx),
                None => div().flex_none().h(px(height)).into_any_element(),
            });
            y += height;
            if let Some(name) = &group.name {
                rows.push((group_key(name), y - ROW));
            }
            let held = self.held.as_ref().map(|held| &held.key);
            let mut own = false;
            for row in &group.rows {
                let share = if self.is_open(row) { 1.0 } else { share };
                if share <= 0.0 {
                    continue;
                }
                rows.push((row.key.clone(), y));
                let is_held = held == Some(&row.key);
                slots.push(Slot {
                    y,
                    group: group.name.clone(),
                    before: Some(row.key.clone()),
                    own: own || is_held,
                });
                own = is_held;
                y += ROW * share;
                let drawn = div()
                    .flex_none()
                    .h(px(ROW * share))
                    .child(self.row(row, true, window, cx));
                shown.push(if share < 1.0 {
                    drawn.overflow_hidden().opacity(share).into_any_element()
                } else {
                    drawn.into_any_element()
                });
            }
            slots.push(Slot {
                y,
                group: group.name.clone(),
                before: None,
                own,
            });
        }
        self.slots = slots;
        (shown, rows)
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let still = std::mem::take(&mut self.still);
        let places = &self.content.places;
        let in_places = places.iter().position(|row| self.is_open(row));
        let in_places = in_places.map(|index| (places[index].key.clone(), ROW * index as f32));
        let places: Vec<AnyElement> = places
            .iter()
            .map(|row| self.row(row, false, window, cx))
            .collect();
        self.forget_lost(cx);
        let (groups, rows) = self.groups(window, cx);
        self.bring_in_sight(&rows, window);
        self.follow_keyboard(&rows, window);
        let drop_line = self.drop_line(window, cx);
        let open = self.content.open.as_ref();
        let in_groups = rows.into_iter().find(|(key, _)| Some(key) == open);
        let in_last = self.content.last.as_ref().filter(|row| self.is_open(row));
        let in_last = in_last.map(|row| (row.key.clone(), OVER_LAST));
        let last = self
            .content
            .last
            .as_ref()
            .map(|row| self.row(row, false, window, cx));
        let [places_mark, groups_mark, last_mark] = &mut self.marks;
        let places_mark = places_mark.draw(in_places, still, window, cx);
        let groups_mark = groups_mark.draw(in_groups, still, window, cx);
        let last_mark = last_mark.draw(in_last, still, window, cx);
        let in_pane = self.ground != Ground::Window;
        let scrolled = self.scroll.offset().y < px(0.0);
        div()
            .flex()
            .flex_none()
            .flex_col()
            .w(px(self.width()))
            .h_full()
            .bg(colors.band)
            .key_context("Sidebar")
            .border_r_1()
            .border_color(colors.line)
            .map(|this| {
                if in_pane {
                    // The pane has a line of its own around it.
                    this.pt(px(10.0)).rounded_l(px(CORNER_CONTAINER - 1.0))
                } else {
                    this.child(self.top(cx))
                }
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .px(px(SIDE))
                    .pb(px(if in_pane { 2.0 } else { 5.0 }))
                    .children(places_mark)
                    .children(places),
            )
            .child(
                self.droppable(div().id("sidebar-groups"), cx)
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .px(px(SIDE))
                    .pb(px(6.0))
                    .border_t_1()
                    .border_color(if scrolled {
                        colors.line
                    } else {
                        gpui::transparent_black()
                    })
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(groups_mark)
                    .children(groups)
                    .children(drop_line)
                    .when(self.content.coming, |this| this.child(coming(colors))),
            )
            .children(self.note(cx))
            .children(last.map(|row| {
                div()
                    .relative()
                    .flex_none()
                    .pt(px(OVER_LAST))
                    .pb(px(7.0))
                    .px(px(SIDE))
                    .border_t_1()
                    .border_color(colors.line)
                    .children(last_mark)
                    .child(row)
            }))
    }
}
