//! A calendar that opens under a field, to choose one day.

use gpui::{
    ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseDownEvent,
    Pixels, Point, Render, Window, div, prelude::*,
};

use super::{
    month::{Month, MonthClick, turned},
    popup::{popup_frame, popup_under, pressed_at},
    when::When,
};
use crate::cloud_time::LocalDay;

/// What a [`DayMenu`] tells its owner: the day that was chosen. The calendar is closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DayChosen(pub LocalDay);

/// The open part of a field for a day. Put it beside the field, in a box that is `relative()`,
/// and call [`DayMenu::toggle`] from the field.
pub struct DayMenu {
    /// A day of the month that is shown, while the calendar is open.
    shown: Option<LocalDay>,
    chosen: Option<LocalDay>,
    under: f32,
    focus: FocusHandle,
    /// Where the press was that closed it, so that the same press doesn't open it again.
    closed_by: Option<Point<Pixels>>,
}

impl DayMenu {
    /// A closed calendar under something `under` high.
    pub fn new(under: f32, cx: &mut Context<Self>) -> Self {
        Self {
            shown: None,
            chosen: None,
            under,
            focus: cx.focus_handle(),
            closed_by: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.shown.is_some()
    }

    /// Opens it at the day that is chosen now, or closes it when it is open.
    pub fn toggle(
        &mut self,
        chosen: Option<LocalDay>,
        click: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let press = self.closed_by.take();
        if self.is_open() || press.is_some_and(|press| pressed_at(click) == Some(press)) {
            self.close(cx);
            return;
        }
        self.open(chosen, window, cx);
    }

    /// Opens it at the day that is chosen now.
    pub fn open(&mut self, chosen: Option<LocalDay>, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = chosen;
        self.shown = Some(chosen.unwrap_or_else(|| When::now().day()));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.shown = None;
        cx.notify();
    }

    fn clicked(&mut self, click: MonthClick, cx: &mut Context<Self>) {
        match click {
            MonthClick::Turn(forward) => {
                self.shown = self.shown.map(|shown| turned(shown, forward));
            }
            MonthClick::Day(day) => {
                self.shown = None;
                cx.emit(DayChosen(day));
            }
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            self.close(cx);
        }
    }

    fn pressed_outside(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.closed_by = Some(event.position);
        self.close(cx);
    }
}

impl EventEmitter<DayChosen> for DayMenu {}

impl Focusable for DayMenu {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DayMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shown) = self.shown else {
            return div().into_any_element();
        };
        let month = Month {
            shown,
            from: self.chosen,
            to: self.chosen,
            today: When::now().day(),
        };
        let menu = cx.weak_entity();
        let month = month.draw(
            move |click, _, cx| {
                menu.update(cx, |menu, cx| menu.clicked(click, cx)).ok();
            },
            cx,
        );
        let frame = popup_frame(cx)
            .id("day-menu")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down_out(cx.listener(Self::pressed_outside))
            .child(month);
        popup_under(self.under, frame).into_any_element()
    }
}
