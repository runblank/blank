//! The filters beside a search field: each is open to see and holds what is picked for it.

use std::rc::Rc;

use blank_ui::Button;
use gpui::{
    App, ClickEvent, Context, Div, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    MouseDownEvent, Pixels, Point, Render, SharedString, Window, div, prelude::*, px,
};

use super::{
    filter::{DaySpan, Filter, FilterValue, Picked},
    filter_chip::{CHIP_HEIGHT, filter_chip, set_filter_chip},
    filter_menu::{MenuClick, OpenFilter},
    popup::{popup_under, pressed_at},
};
use crate::actions::Dismiss;

/// What a [`FilterRow`] tells its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterEvent {
    /// The filter with this key was opened. Read its values under the words searched for and
    /// the other filters, and hand them to [`FilterRow::set_values`].
    Opened(SharedString),
    /// Something else is picked: read the first page again.
    Changed,
}

/// A row of filters, and "Clear all" once one of them is set.
pub struct FilterRow {
    filters: Vec<Filter>,
    picked: Vec<(SharedString, Picked)>,
    open: Option<OpenFilter>,
    /// The filters that find no room go on in another line.
    wraps: bool,
    /// "Clear all" shows once a filter is set.
    clears: bool,
    focus: FocusHandle,
    /// The filter that a press closed, and where the press was, so that the same press doesn't
    /// open it again.
    closed_by: Option<(SharedString, Point<Pixels>)>,
}

impl FilterRow {
    pub fn new(filters: Vec<Filter>, cx: &mut Context<Self>) -> Self {
        Self {
            filters,
            picked: Vec::new(),
            open: None,
            wraps: false,
            clears: true,
            focus: cx.focus_handle(),
            closed_by: None,
        }
    }

    /// Lets the filters go on in another line when a side panel takes their room.
    pub fn wraps(mut self) -> Self {
        self.wraps = true;
        self
    }

    /// Leaves "Clear all" away, where a single filter stands beside other choices.
    pub fn without_clear(mut self) -> Self {
        self.clears = false;
        self
    }

    /// Offers other filters. What was picked for one that is gone is forgotten.
    pub fn set_filters(&mut self, filters: Vec<Filter>, cx: &mut Context<Self>) {
        self.picked
            .retain(|(key, _)| filters.iter().any(|filter| filter.key == *key));
        self.filters = filters;
        self.open = None;
        cx.notify();
    }

    /// Whether nothing is picked.
    pub fn is_empty(&self) -> bool {
        self.picked.is_empty()
    }

    /// What the filter `key` is set to.
    pub fn picked(&self, key: &str) -> Option<&Picked> {
        let picked = self.picked.iter().find(|(at, _)| at == key);
        picked.map(|(_, picked)| picked)
    }

    /// Every filter that is set, by its key.
    pub fn all_picked(&self) -> impl Iterator<Item = (&SharedString, &Picked)> {
        self.picked.iter().map(|(key, picked)| (key, picked))
    }

    /// The keys of the values the filter `key` is set to. None means that every value counts.
    pub fn values(&self, key: &str) -> Vec<SharedString> {
        match self.picked(key) {
            Some(Picked::Values(values)) => values.iter().map(|value| value.key.clone()).collect(),
            _ => Vec::new(),
        }
    }

    /// The days the filter `key` is set to.
    pub fn days(&self, key: &str) -> Option<&DaySpan> {
        match self.picked(key) {
            Some(Picked::Days(days)) => Some(days),
            _ => None,
        }
    }

    /// Takes the values that were asked for with [`FilterEvent::Opened`].
    pub fn set_values(&mut self, key: &str, values: Vec<FilterValue>, cx: &mut Context<Self>) {
        if let Some(open) = self.open.as_mut().filter(|open| open.key == key) {
            open.values = Some(values);
            cx.notify();
        }
    }

    /// Sets the filter `key`, or clears it, and tells the owner.
    pub fn pick(&mut self, key: &str, picked: Option<Picked>, cx: &mut Context<Self>) {
        self.picked.retain(|(at, _)| at != key);
        if let Some(picked) = picked {
            self.picked.push((key.to_string().into(), picked));
        }
        cx.emit(FilterEvent::Changed);
        cx.notify();
    }

    /// Sets every filter at once without telling the owner, such as to what was chosen before.
    pub fn set_all(&mut self, picked: Vec<(SharedString, Picked)>, cx: &mut Context<Self>) {
        self.picked = picked;
        cx.notify();
    }

    /// Clears every filter and tells the owner.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.picked.clear();
        cx.emit(FilterEvent::Changed);
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.open = None;
        cx.notify();
    }

    fn toggle(
        &mut self,
        filter: &Filter,
        click: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let closed = self
            .closed_by
            .take()
            .is_some_and(|(key, press)| key == filter.key && pressed_at(click) == Some(press));
        if closed
            || self
                .open
                .as_ref()
                .is_some_and(|open| open.key == filter.key)
        {
            self.close(cx);
            return;
        }
        self.open = Some(OpenFilter::new(filter, self.days(&filter.key)));
        window.focus(&self.focus, cx);
        if filter.spans.is_none() {
            cx.emit(FilterEvent::Opened(filter.key.clone()));
        }
        cx.notify();
    }

    fn pressed_outside(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.closed_by = self.open.take().map(|open| (open.key, event.position));
        cx.notify();
    }

    /// Takes a click in the open part.
    fn clicked(&mut self, click: MenuClick, cx: &mut Context<Self>) {
        cx.notify();
        let Some(open) = &mut self.open else {
            return;
        };
        let key = open.key.clone();
        let days = match click {
            MenuClick::Value(at) => {
                let picked = self.picked.iter().find(|(filter, _)| *filter == key);
                let picked = open.ticked(at, picked.map(|(_, picked)| picked));
                self.pick(&key, picked, cx);
                return;
            }
            MenuClick::Days(days) => Some(days),
            MenuClick::Month(click) => open.calendar(click),
        };
        if let Some(days) = days {
            self.open = None;
            self.pick(&key, Some(Picked::Days(days)), cx);
        }
    }

    fn filter(&self, filter: &Filter, cx: &mut Context<Self>) -> Div {
        let open = self.open.as_ref().filter(|open| open.key == filter.key);
        let picked = self.picked(&filter.key);
        let (opens, key) = (filter.clone(), filter.key.clone());
        let toggle = cx.listener(move |this, click: &ClickEvent, window, cx| {
            this.toggle(&opens, click, window, cx);
        });
        let clear = cx.listener(move |this, _: &ClickEvent, _, cx| this.pick(&key, None, cx));
        let chip = match picked {
            Some(picked) => set_filter_chip(filter, picked, open.is_some(), toggle, clear, cx),
            None => filter_chip(filter, open.is_some(), toggle, cx),
        };
        let row = cx.entity();
        let click = Rc::new(move |click, _: &mut Window, cx: &mut App| {
            row.update(cx, |row, cx| row.clicked(click, cx));
        });
        let menu = open.and_then(|open| open.draw(picked, click, cx));
        let menu = menu.map(|menu| {
            let menu = menu
                .id("filter-menu")
                .track_focus(&self.focus)
                .on_action(cx.listener(|row, _: &Dismiss, _, cx| row.close(cx)))
                .on_key_down(cx.listener(Self::key_down))
                .on_mouse_down_out(cx.listener(Self::pressed_outside));
            popup_under(CHIP_HEIGHT, menu)
        });
        div().relative().flex_none().child(chip).children(menu)
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        match (event.keystroke.key.as_str(), open.lit) {
            ("down", _) => open.move_lit(true),
            ("up", _) => open.move_lit(false),
            ("enter" | "space", Some(at)) => self.clicked(MenuClick::Value(at), cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl EventEmitter<FilterEvent> for FilterRow {}

impl Focusable for FilterRow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for FilterRow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let filters: Vec<Div> = self
            .filters
            .iter()
            .map(|filter| self.filter(filter, cx))
            .collect();
        div()
            .flex()
            .when(!self.wraps, |this| this.flex_none())
            .when(self.wraps, |this| this.flex_wrap().min_w_0())
            .gap(px(8.0))
            .children(filters)
            .when(self.clears && !self.is_empty(), |this| {
                this.child(
                    Button::new("clear-filters", "Clear all")
                        .quiet()
                        .on_click(cx.listener(|this, _, _, cx| this.clear(cx))),
                )
            })
    }
}
