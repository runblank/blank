//! A menu that opens under a button: choices with headings, icons and a few more words, and a
//! search line on top when there are many.

use blank_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, MouseDownEvent, Pixels, Point, Render, SharedString, Subscription, Window, div,
    prelude::*, px,
};

use super::{
    find_field::find_box,
    menu_line::MenuLine,
    popup::{popup_frame, popup_under, popup_under_right, pressed_at},
};
use crate::actions::Dismiss;

/// A menu with more choices than this gets a search line.
const SEARCH_FROM: usize = 15;
/// How high the choices of a menu with a search line grow before they scroll.
const LONG_HEIGHT: f32 = 262.0;

/// What a [`Menu`] tells its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEvent {
    /// The choice with this key was taken. The menu is closed.
    Taken(SharedString),
}

/// The open part of a menu. Put it beside its button, in a box that is `relative()`, and call
/// [`Menu::toggle`] from the button.
pub struct Menu {
    lines: Vec<MenuLine>,
    open: bool,
    /// It was opened with so many choices that it has a search line.
    long: bool,
    /// The owner finds the choices for what is typed.
    asks: bool,
    lit: Option<usize>,
    under: f32,
    /// How wide the button is at whose right edge the menu ends.
    ends_with: Option<f32>,
    min_width: f32,
    focus: FocusHandle,
    search: Entity<TextInput>,
    /// Where the press was that closed the menu, so that the same press doesn't open it again.
    closed_by: Option<Point<Pixels>>,
    _typed: Subscription,
}

impl Menu {
    /// A closed menu under something `under` high.
    pub fn new(under: f32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new(window, cx).with_placeholder("Search"));
        let typed = cx.subscribe(&search, |this, _, event, cx| match event {
            TextInputEvent::Changed => {
                this.lit = this.first(cx);
                cx.notify();
            }
            TextInputEvent::Submitted(_) => this.take_lit(cx),
        });
        Self {
            lines: Vec::new(),
            open: false,
            long: false,
            asks: false,
            lit: None,
            under,
            ends_with: None,
            min_width: 0.0,
            focus: cx.focus_handle(),
            search,
            closed_by: None,
            _typed: typed,
        }
    }

    /// Lets the menu end at the right edge of its button, which is `width` wide, for a button
    /// at the right of a page.
    pub fn ends_with(mut self, width: f32) -> Self {
        self.ends_with = Some(width);
        self
    }

    /// Makes the menu at least this wide, such as the field it belongs to.
    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    /// Makes an open menu at least as wide as its field is drawn now.
    pub fn set_min_width(&mut self, width: f32) {
        self.min_width = width;
    }

    /// Leaves it to the owner to find the choices for what is typed. Observe the menu, read
    /// [`Menu::typed`] and give it the choices with [`Menu::set_lines`].
    pub fn asking(mut self) -> Self {
        self.asks = true;
        self
    }

    /// What is typed in the search line.
    pub fn typed<'a>(&self, cx: &'a App) -> &'a str {
        self.search.read(cx).text().trim()
    }

    /// Shows other lines in the open menu.
    pub fn set_lines(&mut self, lines: Vec<MenuLine>, cx: &mut Context<Self>) {
        self.lines = lines;
        self.lit = self.first(cx);
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the menu with `lines`, or closes it when it is open.
    pub fn toggle(
        &mut self,
        lines: Vec<MenuLine>,
        click: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let press = self.closed_by.take();
        if self.open || press.is_some_and(|press| pressed_at(click) == Some(press)) {
            self.close(cx);
            return;
        }
        let choices = lines.iter().filter_map(MenuLine::choice).count();
        self.long = choices >= SEARCH_FROM;
        self.lines = lines;
        self.open = true;
        self.search.update(cx, |search, cx| search.clear(cx));
        self.lit = None;
        let focus = if self.long {
            self.search.focus_handle(cx)
        } else {
            self.focus.clone()
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        cx.notify();
    }

    /// Whether the line is shown with what is typed in the search line.
    fn shows(&self, line: &MenuLine, typed: &str) -> bool {
        typed.is_empty()
            || self.asks
            || line
                .choice()
                .is_some_and(|choice| choice.words.to_lowercase().contains(typed))
    }

    /// The places of the choices that are shown and can be taken.
    fn takeable(&self, cx: &App) -> Vec<usize> {
        let typed = self.search.read(cx).text().trim().to_lowercase();
        let lines = self.lines.iter().enumerate();
        lines
            .filter(|(_, line)| self.shows(line, &typed))
            .filter(|(_, line)| line.choice().is_some_and(|choice| !choice.disabled))
            .map(|(at, _)| at)
            .collect()
    }

    fn first(&self, cx: &App) -> Option<usize> {
        if self.search.read(cx).is_empty() {
            return None;
        }
        self.takeable(cx).first().copied()
    }

    fn take_lit(&mut self, cx: &mut Context<Self>) {
        if let Some(at) = self.lit {
            self.take(at, cx);
        }
    }

    fn take(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(choice) = self.lines.get(at).and_then(MenuLine::choice) else {
            return;
        };
        let key = choice.key.clone();
        self.close(cx);
        cx.emit(MenuEvent::Taken(key));
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let places = self.takeable(cx);
        let now = self
            .lit
            .and_then(|lit| places.iter().position(|at| *at == lit));
        match event.keystroke.key.as_str() {
            "down" => {
                let next = now.map_or(0, |now| (now + 1).min(places.len().saturating_sub(1)));
                self.lit = places.get(next).copied();
            }
            "up" => {
                let next = now.map_or(places.len().saturating_sub(1), |now| now.saturating_sub(1));
                self.lit = places.get(next).copied();
            }
            "enter" => self.take_lit(cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn pressed_outside(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.closed_by = Some(event.position);
        self.close(cx);
    }

    fn draw_line(&self, at: usize, line: &MenuLine, cx: &mut Context<Self>) -> AnyElement {
        let drawn = line.draw(self.lit == Some(at), cx);
        if line.choice().is_none_or(|choice| choice.disabled) {
            return drawn.into_any_element();
        }
        drawn
            .id(("menu-line", at))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.take(at, cx)))
            .into_any_element()
    }
}

impl EventEmitter<MenuEvent> for Menu {}

impl Focusable for Menu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Menu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let long = self.long;
        let typed = self.search.read(cx).text().trim().to_lowercase();
        let lines: Vec<AnyElement> = self
            .lines
            .iter()
            .enumerate()
            .filter(|(_, line)| self.shows(line, &typed))
            .map(|(at, line)| self.draw_line(at, line, cx))
            .collect();
        let frame = popup_frame(cx)
            .id("menu")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.close(cx)))
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down_out(cx.listener(Self::pressed_outside))
            .flex()
            .flex_col()
            .p(px(4.0))
            .min_w(px(self.min_width.min(300.0)))
            .when(long, |this| {
                let search = find_box(&self.search, cx);
                this.child(search.flex_none().mx(px(2.0)).mt(px(2.0)).mb(px(5.0)))
            })
            .child(
                div()
                    .id("menu-lines")
                    .flex()
                    .flex_col()
                    .when(long, |this| this.max_h(px(LONG_HEIGHT)).overflow_y_scroll())
                    .children(lines),
            );
        match self.ends_with {
            Some(width) => popup_under_right(width, self.under, frame).into_any_element(),
            None => popup_under(self.under, frame).into_any_element(),
        }
    }
}
