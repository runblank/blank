//! A field with a menu of choices, and after a line the one that is none of them, such as the
//! columns of a list and then no column.

use blank_theme::ActiveTheme;
use blank_ui::icons;
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Render, SharedString,
    Subscription, Window, div, prelude::*, px, svg,
};

use crate::whatsapp::parts::{FieldLook, Menu, MenuChoice, MenuEvent, MenuLine, form_frame};

/// How high the field is.
const HEIGHT: f32 = 30.0;

/// The menu is at least this wide.
const MENU_WIDTH: f32 = 300.0;

/// Another choice was taken.
pub struct Chose;

/// The field. What is chosen goes by its key, and no choice has an empty one: that is the key
/// of what stands after the line.
pub struct Choice {
    choices: Vec<(SharedString, SharedString)>,
    other: SharedString,
    chosen: SharedString,
    bad: bool,
    menu: Entity<Menu>,
    focus: FocusHandle,
    _taken: Subscription,
}

impl EventEmitter<Chose> for Choice {}

impl Choice {
    /// A field without choices yet. `other` is what stands after the line.
    pub fn new(
        other: &'static str,
        chosen: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let menu = cx.new(|cx| Menu::new(HEIGHT, window, cx).min_width(MENU_WIDTH));
        let taken = cx.subscribe(&menu, |this, _, event, cx| {
            let MenuEvent::Taken(key) = event;
            if this.chosen != *key {
                this.chosen = key.clone();
                cx.emit(Chose);
            }
            cx.notify();
        });
        Self {
            choices: Vec::new(),
            other: other.into(),
            chosen: chosen.into(),
            bad: false,
            menu,
            focus: cx.focus_handle().tab_stop(true),
            _taken: taken,
        }
    }

    /// The key of what is chosen, or nothing for what stands after the line.
    pub fn chosen(&self) -> &str {
        &self.chosen
    }

    pub fn choose(&mut self, key: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.chosen = key.into();
        cx.notify();
    }

    /// Offers these, each with its key and its name.
    pub fn offer(&mut self, choices: Vec<(SharedString, SharedString)>, cx: &mut Context<Self>) {
        self.choices = choices;
        cx.notify();
    }

    pub fn set_bad(&mut self, bad: bool, cx: &mut Context<Self>) {
        if self.bad != bad {
            self.bad = bad;
            cx.notify();
        }
    }

    /// Closes the menu. Returns whether it was open.
    pub fn close(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.menu.read(cx).is_open();
        if open {
            self.menu.update(cx, |menu, cx| menu.close(cx));
        }
        open
    }

    /// What the field says. A choice that isn't offered yet goes by its key.
    fn words(&self) -> SharedString {
        if self.chosen.is_empty() {
            return self.other.clone();
        }
        let mut choices = self.choices.iter();
        let found = choices.find(|(key, _)| *key == self.chosen);
        found.map_or_else(|| self.chosen.clone(), |(_, name)| name.clone())
    }

    fn lines(&self) -> Vec<MenuLine> {
        let choice = |key: &SharedString, name: &SharedString| {
            let chosen = *key == self.chosen;
            MenuLine::from(MenuChoice::new(key.clone(), name.clone()).chosen(chosen))
        };
        let mut lines: Vec<_> = self
            .choices
            .iter()
            .map(|(key, name)| choice(key, name))
            .collect();
        if !lines.is_empty() {
            lines.push(MenuLine::Separator);
        }
        lines.push(choice(&SharedString::default(), &self.other));
        lines
    }
}

impl Focusable for Choice {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Choice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let held = self.menu.read(cx).is_open() || self.focus.is_focused(window);
        let look = FieldLook {
            bad: self.bad,
            disabled: false,
        };
        let arrow = svg()
            .data(icons::CHEVRON_DOWN)
            .flex_none()
            .size(px(13.0))
            .text_color(cx.theme().colors.soft);
        let field = form_frame(look, held, cx)
            .id("choice")
            .track_focus(&self.focus)
            .h(px(HEIGHT))
            .gap(px(5.0))
            .px(px(9.0))
            .cursor_pointer()
            .child(div().flex_1().min_w_0().truncate().child(self.words()))
            .child(arrow)
            .on_click(cx.listener(|this, click, window, cx| {
                let lines = this.lines();
                let menu = &this.menu;
                menu.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
            }));
        div().relative().child(field).child(self.menu.clone())
    }
}
