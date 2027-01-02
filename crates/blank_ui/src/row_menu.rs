//! Row menus: a small mark on a row that opens a short list of things to do with it.

use std::{cell::RefCell, rc::Rc};

use blank_theme::ActiveTheme;
use gpui::{
    Anchor, AnchoredPositionMode, App, Bounds, BoxShadow, ClickEvent, Div, ElementId, EntityId,
    EventEmitter, FocusHandle, Focusable, IntoElement, KeyBinding, MouseDownEvent, Pixels, Render,
    SharedString, Stateful, Subscription, Window, actions, anchored, canvas, deferred, div, point,
    prelude::*, px, svg,
};

use crate::motion::{Leave, QUICK, Side};
use crate::{TextStyles, icons};

actions!(row_menu, [Activate, MoveDown, MoveUp, Dismiss]);

/// The size of the mark's box.
const MARK_SIZE: f32 = 28.0;
/// The size of the icon inside the mark.
const DOTS_SIZE: f32 = 17.0;
/// The height of one item in the list.
const ITEM_HEIGHT: f32 = 26.0;
/// The smallest width of the list.
const MIN_LIST_WIDTH: f32 = 160.0;
/// The same in a list of a few short names, and how far that stays from the window's edges.
const SHORT_ITEM_HEIGHT: f32 = 27.0;
const SHORT_LIST_WIDTH: f32 = 142.0;
const SHORT_WINDOW_MARGIN: f32 = 12.0;
/// The largest width of the list.
const MAX_LIST_WIDTH: f32 = 280.0;
/// How far below the mark the list starts.
const LIST_GAP: f32 = 4.0;
/// How far above the mark the list ends when it opens upward.
const UPWARD_GAP: f32 = 6.0;
/// How much room the list keeps from the window's edges.
const WINDOW_MARGIN: f32 = 8.0;
/// The drawing priority that puts the list above everything else in the window.
const LIST_PRIORITY: usize = 100;

/// One named thing to do with a row.
#[derive(Clone)]
pub struct RowMenuItem {
    label: SharedString,
    dangerous: bool,
    disabled: bool,
    separated: bool,
}

impl RowMenuItem {
    /// Creates an item with its name.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            dangerous: false,
            disabled: false,
            separated: false,
        }
    }

    /// Shows the item in red, for the one thing that cannot be taken back.
    pub fn dangerous(mut self) -> Self {
        self.dangerous = true;
        self
    }

    /// Switches the item off: its words are quiet and it cannot be taken.
    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    /// Draws a thin line above the item, after the item before it.
    pub fn separated(mut self) -> Self {
        self.separated = true;
        self
    }
}

/// What a [`RowMenu`] tells its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowMenuEvent {
    /// The person took the item at this position in the list.
    Taken(usize),
}

/// The "more" mark on a row and the list it opens. Create it with
/// `cx.new(|cx| RowMenu::new(items, cx))`.
pub struct RowMenu {
    focus_handle: FocusHandle,
    items: Vec<RowMenuItem>,
    icon: &'static [u8],
    upward: bool,
    short: bool,
    open: bool,
    active: Option<usize>,
    mark_hovered: bool,
    mark_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    blur_subscription: Option<Subscription>,
    leave: Leave<()>,
}

impl RowMenu {
    /// Creates a closed row menu holding `items`, with its mark in the tab order.
    pub fn new(items: Vec<RowMenuItem>, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            items,
            icon: icons::ELLIPSIS,
            upward: false,
            short: false,
            open: false,
            active: None,
            mark_hovered: false,
            mark_bounds: Rc::new(RefCell::new(None)),
            blur_subscription: None,
            leave: Leave::new().distance(4.0).appear(4.0, QUICK),
        }
    }

    /// Whether the list is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Keeps the mark out of the tab order; the owner moves the keyboard to it.
    pub fn no_tab_stop(mut self) -> Self {
        self.focus_handle = self.focus_handle.clone().tab_stop(false);
        self
    }

    /// Draws `icon` inside the mark instead of the three dots.
    pub fn icon(mut self, icon: &'static [u8]) -> Self {
        self.icon = icon;
        self
    }

    /// Opens the list upward from the mark's left edge instead of downward from its right edge.
    pub fn upward(mut self) -> Self {
        self.upward = true;
        self
    }

    /// Keeps the list as narrow as a few short names allow, with no line between them. It
    /// opens from the mark's left edge as far as the window allows, and marks an item only
    /// for the keyboard.
    pub fn short(mut self) -> Self {
        self.short = true;
        self
    }

    /// Whether the item at `index` can be taken.
    fn enabled(&self, index: usize) -> bool {
        self.items.get(index).is_some_and(|item| !item.disabled)
    }

    /// The first item that can be taken.
    fn first_enabled(&self) -> Option<usize> {
        (0..self.items.len()).find(|&index| self.enabled(index))
    }

    /// The last item that can be taken.
    fn last_enabled(&self) -> Option<usize> {
        (0..self.items.len())
            .rev()
            .find(|&index| self.enabled(index))
    }

    /// The next item after `from` that can be taken.
    fn next_enabled(&self, from: usize) -> Option<usize> {
        ((from + 1)..self.items.len()).find(|&index| self.enabled(index))
    }

    /// The item before `from` that can be taken.
    fn prev_enabled(&self, from: usize) -> Option<usize> {
        (0..from).rev().find(|&index| self.enabled(index))
    }

    /// Opens the list with its first item under the keys. `instant` opens it
    /// without motion, as a key press does.
    fn open_list(&mut self, instant: bool, cx: &mut Context<Self>) {
        if instant {
            self.leave.skip_next_appear();
        }
        self.open = true;
        self.active = match self.short && !instant {
            true => None,
            false => self.first_enabled(),
        };
        cx.notify();
    }

    /// Closes the list and puts the keyboard back on the mark.
    fn close_to_mark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        self.active = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Takes the item at `index`, closes the list and tells the owner.
    fn take(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.enabled(index) {
            return;
        }
        self.open = false;
        self.active = None;
        window.focus(&self.focus_handle, cx);
        cx.emit(RowMenuEvent::Taken(index));
        cx.notify();
    }

    /// Takes the item under the keys.
    fn take_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.active {
            self.take(index, window, cx);
        }
    }

    /// Opens the list, or takes the item under the keys when it is open.
    fn on_activate(&mut self, _: &Activate, window: &mut Window, cx: &mut Context<Self>) {
        if self.open {
            self.take_active(window, cx);
        } else {
            self.open_list(true, cx);
        }
    }

    /// Moves down through the items that are not switched off.
    fn on_move_down(&mut self, _: &MoveDown, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let next = match self.active {
            Some(index) => self.next_enabled(index).or(Some(index)),
            None => self.first_enabled(),
        };
        if next != self.active {
            self.active = next;
            cx.notify();
        }
    }

    /// Moves up through the items that are not switched off.
    fn on_move_up(&mut self, _: &MoveUp, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let previous = match self.active {
            Some(index) => self.prev_enabled(index).or(Some(index)),
            None => self.last_enabled(),
        };
        if previous != self.active {
            self.active = previous;
            cx.notify();
        }
    }

    /// Closes the list with Esc and puts the keyboard back on the mark.
    fn on_dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.close_to_mark(window, cx);
    }

    /// Opens the list when the mark is clicked, or closes it when it is open, and keeps
    /// the click in the mark.
    fn on_mark_click(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self.open {
            self.close_to_mark(window, cx);
        } else {
            window.focus(&self.focus_handle, cx);
            self.open_list(false, cx);
        }
    }

    /// Notes whether the pointer rests on the mark.
    fn on_mark_hover(&mut self, hovered: &bool, _window: &mut Window, cx: &mut Context<Self>) {
        if self.mark_hovered != *hovered {
            self.mark_hovered = *hovered;
            cx.notify();
        }
    }

    /// Puts the item under the pointer under the keys too.
    fn on_item_hover(
        &mut self,
        index: usize,
        hovered: &bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if *hovered && self.enabled(index) && self.active != Some(index) {
            self.active = Some(index);
            cx.notify();
        }
    }

    /// Takes an item clicked in the list and keeps the click in the list.
    fn on_item_click(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.take(index, window, cx);
    }

    /// Closes the list when the pointer is pressed outside it and the mark.
    fn on_click_outside(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.open {
            return;
        }
        if self
            .mark_bounds
            .borrow()
            .as_ref()
            .is_some_and(|bounds| bounds.contains(&event.position))
        {
            return;
        }
        self.open = false;
        self.active = None;
        cx.notify();
    }

    /// Builds the floating list of items. While `open` is false it is only
    /// fading out and takes nothing.
    fn render_list(&self, menu_id: EntityId, open: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let (item_height, width) = match self.short {
            true => (SHORT_ITEM_HEIGHT, SHORT_LIST_WIDTH),
            false => (ITEM_HEIGHT, MIN_LIST_WIDTH),
        };
        let mut items = Vec::new();
        let mut previous_dangerous = false;
        for (index, item) in self.items.iter().enumerate() {
            let apart = item.dangerous && !previous_dangerous && !self.short;
            if index > 0 && (item.separated || apart) {
                items.push(
                    div()
                        .flex_none()
                        .h(px(1.0))
                        .mx(px(8.0))
                        .my(px(4.0))
                        .bg(colors.line)
                        .into_any_element(),
                );
            }
            previous_dangerous = item.dangerous;
            let base: ElementId = ("row-menu-item", menu_id).into();
            let id = (base, index.to_string());
            let active = !item.disabled && self.active == Some(index);
            let words = if item.disabled {
                colors.off
            } else if item.dangerous {
                colors.bad
            } else {
                colors.ink
            };
            let pick = if item.dangerous {
                colors.bad_fill
            } else {
                colors.pick
            };

            items.push(
                div()
                    .id(id)
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(item_height))
                    .px(px(if self.short { 9.0 } else { 8.0 }))
                    .rounded(px(4.0))
                    .text_body()
                    .text_color(words)
                    .when(active, |this| this.bg(pick))
                    .when(!item.disabled && open, |this| {
                        this.hover(move |style| style.bg(pick))
                            .cursor_pointer()
                            .on_hover(cx.listener(move |this, hovered, window, cx| {
                                this.on_item_hover(index, hovered, window, cx)
                            }))
                            .on_click(cx.listener(move |this, _event, window, cx| {
                                this.on_item_click(index, window, cx)
                            }))
                    })
                    .child(div().min_w_0().truncate().child(item.label.clone()))
                    .into_any_element(),
            );
        }

        div()
            .id(("row-menu-list", menu_id))
            .occlude()
            .when(open, |this| {
                this.on_mouse_down_out(cx.listener(Self::on_click_outside))
            })
            .flex()
            .flex_col()
            .min_w(px(width))
            .max_w(px(MAX_LIST_WIDTH))
            .p(px(4.0))
            .rounded(px(8.0))
            .bg(colors.raise)
            .border_1()
            .border_color(colors.edge)
            .shadow(vec![
                BoxShadow::new(px(0.0), px(7.0), colors.shade).blur_radius(px(20.0)),
            ])
            .children(items)
    }
}

impl Render for RowMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.blur_subscription.is_none() {
            let subscription = cx.on_blur(&self.focus_handle, window, |this, _window, cx| {
                if this.open {
                    this.open = false;
                    this.active = None;
                    cx.notify();
                }
            });
            self.blur_subscription = Some(subscription);
        }
        let colors = cx.theme().colors;
        let menu_id = cx.entity_id();
        let context = if self.open {
            "RowMenuOpen"
        } else {
            "RowMenuClosed"
        };
        let keyboard = !self.short || window.last_input_was_keyboard();
        let focused = self.focus_handle.is_focused(window) && keyboard;
        let highlighted = focused || self.mark_hovered;
        let dots_color = match highlighted || self.short {
            true => colors.ink,
            false => colors.soft,
        };

        let mark_bounds = self.mark_bounds.clone();
        let mark = div()
            .id(("row-menu-mark", menu_id))
            .occlude()
            .track_focus(&self.focus_handle)
            .key_context(context)
            .on_action(cx.listener(Self::on_activate))
            .on_action(cx.listener(Self::on_move_down))
            .on_action(cx.listener(Self::on_move_up))
            .on_action(cx.listener(Self::on_dismiss))
            .on_click(cx.listener(Self::on_mark_click))
            .on_hover(cx.listener(Self::on_mark_hover))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(MARK_SIZE))
            .rounded(px(6.0))
            .cursor_pointer()
            .when(highlighted, |this| this.bg(colors.fill))
            .child(
                svg()
                    .data(self.icon)
                    .flex_none()
                    .size(px(DOTS_SIZE))
                    .text_color(dots_color),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        *mark_bounds.borrow_mut() = Some(bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );

        let mut leave = std::mem::take(&mut self.leave);
        if self.open {
            if !leave.is_open() {
                leave.show(());
            }
        } else if leave.is_open() {
            leave.close(cx);
        }
        let side = if self.upward {
            Side::Above
        } else {
            Side::Below
        };
        let menu = leave.draw(("row-menu-leave", menu_id), side, |_, open| {
            self.render_list(menu_id, open, cx)
        });
        self.leave = leave;
        let mut wrapper = div().relative().flex_none().child(mark);
        if let Some(menu) = menu {
            let (anchor, position, offset) = if self.upward {
                (
                    Anchor::BottomLeft,
                    point(px(0.0), px(-MARK_SIZE)),
                    point(px(0.0), px(-UPWARD_GAP)),
                )
            } else if self.short {
                (
                    Anchor::TopLeft,
                    point(px(0.0), px(0.0)),
                    point(px(0.0), px(LIST_GAP)),
                )
            } else {
                (
                    Anchor::TopRight,
                    point(px(MARK_SIZE), px(0.0)),
                    point(px(0.0), px(LIST_GAP)),
                )
            };
            let margin = match self.short {
                true => SHORT_WINDOW_MARGIN,
                false => WINDOW_MARGIN,
            };
            wrapper = wrapper.child(
                deferred(
                    anchored()
                        .position_mode(AnchoredPositionMode::Local)
                        .anchor(anchor)
                        .position(position)
                        .offset(offset)
                        .snap_to_window_with_margin(px(margin))
                        .child(menu),
                )
                .with_priority(LIST_PRIORITY),
            );
        }
        wrapper
    }
}

impl Focusable for RowMenu {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<RowMenuEvent> for RowMenu {}

/// Registers the row menu's key bindings (key contexts "RowMenuClosed" and
/// "RowMenuOpen"). Call once at start-up.
pub fn bind_row_menu_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Activate, Some("RowMenuClosed")),
        KeyBinding::new("enter", Activate, Some("RowMenuOpen")),
        KeyBinding::new("down", MoveDown, Some("RowMenuOpen")),
        KeyBinding::new("up", MoveUp, Some("RowMenuOpen")),
        KeyBinding::new("escape", Dismiss, Some("RowMenuOpen")),
    ]);
}
