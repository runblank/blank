use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use blank_theme::ActiveTheme;
use gpui::{
    Anchor, AnchoredPositionMode, App, Bounds, BoxShadow, ClickEvent, Context, Div, Entity,
    EventEmitter, FocusHandle, Focusable, IntoElement, KeyDownEvent, MouseDownEvent, Pixels,
    Render, ScrollStrategy, SharedString, Stateful, Subscription, UniformListScrollHandle, Window,
    actions, anchored, canvas, deferred, div, point, prelude::*, px, size, svg, uniform_list,
};

use crate::field::TALL_HEIGHT;
use crate::motion::{Leave, QUICK, Side};
use crate::sizes::{CONTROL_HEIGHT, CORNER_CONTAINER, CORNER_CONTROL, CORNER_SMALL};
use crate::{TextInput, TextInputEvent, TextStyles, icons};

const ROW_HEIGHT: f32 = 26.0;
const VISIBLE_ROWS: usize = 8;
const MAX_WIDTH: f32 = 360.0;

/// What a row has beside its words: its edges, and the mark of the chosen one.
const BESIDE_WORDS: f32 = 53.0;

actions!(
    pick_list,
    [
        PickListMoveUp,
        PickListMoveDown,
        PickListMoveToFirst,
        PickListMoveToLast,
        PickListEnter,
        PickListSpace,
        PickListEscape,
    ]
);

/// One choice in a [`PickList`]: a key the caller knows and the words a person reads.
#[derive(Clone, PartialEq, Eq)]
pub struct PickChoice {
    /// The value handed back when this choice is picked.
    pub key: SharedString,
    /// The words shown on the row.
    pub label: SharedString,
}

impl PickChoice {
    /// Creates a choice with the given key and words.
    pub fn new(key: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
        }
    }
}

/// Height of a field in the line under a long list.
const LOW_HEIGHT: f32 = 26.0;

/// The height of a [`PickList`] field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickListSize {
    /// 28 px high, for a field of its own.
    #[default]
    Regular,
    /// 28 px high, for use inside a sheet's field row.
    Compact,
    /// 30 px high, for a form with sections.
    Tall,
    /// 26 px high, for the line under a long list.
    Low,
}

/// Events emitted by a [`PickList`].
#[derive(Clone, PartialEq, Eq)]
pub enum PickListEvent {
    /// A person picked a choice. `Some` carries its key; `None` is the none choice.
    Picked(Option<SharedString>),
    /// The search text changed. Carries the new text.
    SearchChanged(String),
    /// The list was closed without a pick.
    Closed,
}

/// A field that shows the chosen value and opens a pick-list of choices under it.
/// A GPUI entity: create it with `cx.new(|cx| PickList::new(window, cx))`.
pub struct PickList {
    focus_handle: FocusHandle,
    choices: Vec<PickChoice>,
    selected: Option<SharedString>,
    placeholder: SharedString,
    none_label: Option<SharedString>,
    disabled: bool,
    bad: bool,
    loading: bool,
    searchable: bool,
    /// Whether the search line narrows the choices here, without help from the caller.
    filters: bool,
    /// The search text the choices are narrowed by, in lower case.
    filter: String,
    /// Whether the open list grows beyond the field for long words.
    grows: bool,
    size: PickListSize,
    open: bool,
    highlighted: Option<usize>,
    scroll_to_highlight: bool,
    typed: String,
    last_typed: Option<Instant>,
    list_scroll: UniformListScrollHandle,
    field_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    search: Entity<TextInput>,
    search_handle: FocusHandle,
    menu: Leave<()>,
    _subscriptions: [Subscription; 3],
}

impl PickList {
    /// Creates a closed, enabled pick-list with no choices and no chosen value.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle().tab_stop(true);
        let search = cx.new(|cx| TextInput::new(window, cx).with_placeholder("Search"));
        let search_handle = search.focus_handle(cx);
        let search_events =
            cx.subscribe_in(&search, window, |this, _, event, window, cx| match event {
                TextInputEvent::Changed => {
                    let text = this.search.read(cx).text().to_string();
                    if this.filters {
                        this.filter = text.trim().to_lowercase();
                        if this.open {
                            let row = this.starting_highlight(cx);
                            this.set_highlight(row);
                        }
                        cx.notify();
                    }
                    cx.emit(PickListEvent::SearchChanged(text));
                }
                TextInputEvent::Submitted(_) => {
                    if this.open {
                        this.pick_highlighted(window, cx);
                    }
                }
            });
        let self_blur = cx.on_blur(&focus_handle, window, |this, window, cx| {
            if !this.open {
                return;
            }
            if this.searchable
                && window
                    .focused(cx)
                    .is_some_and(|handle| handle == this.search_handle)
            {
                return;
            }
            this.close_without_pick(false, window, cx);
        });
        let search_blur = cx.on_blur(&search_handle, window, |this, window, cx| {
            if !this.open || !this.searchable {
                return;
            }
            let focus_field = window
                .focused(cx)
                .is_some_and(|handle| handle == this.focus_handle);
            if !focus_field {
                this.close_without_pick(false, window, cx);
            }
        });
        Self {
            focus_handle,
            choices: Vec::new(),
            selected: None,
            placeholder: "Choose".into(),
            none_label: Some("None".into()),
            disabled: false,
            bad: false,
            loading: false,
            searchable: false,
            filters: false,
            filter: String::new(),
            grows: false,
            size: PickListSize::Regular,
            open: false,
            highlighted: None,
            scroll_to_highlight: false,
            typed: String::new(),
            last_typed: None,
            list_scroll: UniformListScrollHandle::new(),
            field_bounds: Rc::new(RefCell::new(None)),
            search,
            search_handle,
            menu: Leave::new().distance(4.0).appear(4.0, QUICK),
            _subscriptions: [search_events, self_blur, search_blur],
        }
    }

    /// Builder: the choices the open list shows.
    pub fn with_choices(mut self, choices: Vec<PickChoice>) -> Self {
        self.choices = choices;
        self
    }

    /// Builder: the key of the chosen choice.
    pub fn with_chosen(mut self, key: impl Into<SharedString>) -> Self {
        self.selected = Some(key.into());
        self
    }

    /// Builder: the quiet words shown while nothing is chosen. Defaults to `Choose`.
    pub fn with_placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Builder: the words of the none choice, which is the first row. Defaults to `None`.
    pub fn with_none_label(mut self, label: impl Into<SharedString>) -> Self {
        self.none_label = Some(label.into());
        self
    }

    /// Builder: leaves out the none choice.
    pub fn with_no_none(mut self) -> Self {
        self.none_label = None;
        self
    }

    /// Builder: disables the field.
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.update_tab_stop();
        self
    }

    /// Builder: says that choices are still being read.
    pub fn with_loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// Builder: whether the open list has a search line on top. The caller answers what is
    /// typed there by giving new choices.
    pub fn with_search(mut self, searchable: bool) -> Self {
        self.searchable = searchable;
        self
    }

    /// Builder: puts a search line on top that narrows the given choices by itself.
    pub fn with_filter(mut self) -> Self {
        self.searchable = true;
        self.filters = true;
        self
    }

    /// Builder: chooses the field's height.
    pub fn with_size(mut self, size: PickListSize) -> Self {
        self.size = size;
        self
    }

    /// Builder: makes the open list as wide as its longest words, also where it would otherwise
    /// stay narrower than its field.
    pub fn with_room_for_words(mut self) -> Self {
        self.grows = true;
        self
    }

    /// Builder: uses the compact, 32 px height.
    pub fn compact(self) -> Self {
        self.with_size(PickListSize::Compact)
    }

    /// Whether the list is open right now.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The key of the chosen choice, if one is chosen.
    pub fn chosen(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// The text in the search line right now.
    pub fn search_text(&self, cx: &App) -> String {
        self.search.read(cx).text().to_string()
    }

    /// Puts text into the search line, as if it had been typed.
    pub fn set_search_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.set_text(text, cx));
    }

    /// Gives the list new choices. The keys go to the first real choice while the
    /// search line holds text, or to the chosen row while it is empty.
    pub fn set_choices(&mut self, choices: Vec<PickChoice>, cx: &mut Context<Self>) {
        self.choices = choices;
        if self.open {
            let row = self.starting_highlight(cx);
            self.set_highlight(row);
        }
        cx.notify();
    }

    /// Shows a new chosen value without telling anyone it was picked.
    pub fn set_chosen(&mut self, chosen: Option<SharedString>, cx: &mut Context<Self>) {
        self.selected = chosen;
        cx.notify();
    }

    /// Enables or disables the field. A disabled field is not a tab stop.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.disabled = disabled;
        self.update_tab_stop();
        if disabled {
            self.open = false;
        }
        cx.notify();
    }

    /// Draws the border red, for a choice that is missing or wrong.
    pub fn set_bad(&mut self, bad: bool, cx: &mut Context<Self>) {
        if self.bad != bad {
            self.bad = bad;
            cx.notify();
        }
    }

    /// Says that choices are still being read.
    pub fn set_loading(&mut self, loading: bool, cx: &mut Context<Self>) {
        self.loading = loading;
        if self.open && loading {
            self.set_highlight(None);
        } else if self.open {
            let row = self.starting_highlight(cx);
            self.set_highlight(row);
        }
        cx.notify();
    }

    /// Opens the list under the field without motion. Does nothing while disabled or already
    /// open.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_with(window, cx, true);
    }

    /// Opens the list, standing still at once when `instant` is true.
    fn open_with(&mut self, window: &mut Window, cx: &mut Context<Self>, instant: bool) {
        if self.disabled || self.open {
            return;
        }
        if instant {
            self.menu.skip_next_appear();
        }
        self.open = true;
        self.filter.clear();
        let row = self.initial_highlight();
        self.set_highlight(row);
        if self.searchable {
            self.search.update(cx, |search, cx| search.clear(cx));
            self.search_handle.focus(window, cx);
        } else {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    /// Keeps the focus handle out of the tab order while the field is disabled.
    fn update_tab_stop(&mut self) {
        self.focus_handle = self.focus_handle.clone().tab_stop(!self.disabled);
    }

    /// The height of the closed field.
    fn height(&self) -> gpui::Pixels {
        match self.size {
            PickListSize::Regular | PickListSize::Compact => px(CONTROL_HEIGHT),
            PickListSize::Tall => px(TALL_HEIGHT),
            PickListSize::Low => px(LOW_HEIGHT),
        }
    }

    /// The rows the open list shows right now.
    fn rows(&self) -> Vec<Row> {
        if self.loading {
            return vec![Row::Quiet("Loading")];
        }
        let shown = self.shown_choices();
        if shown.is_empty() {
            return vec![Row::Quiet("Nothing found")];
        }
        let mut rows = Vec::with_capacity(shown.len() + 1);
        if self.none_label.is_some() {
            rows.push(Row::NoneChoice);
        }
        rows.extend(shown.into_iter().map(Row::Choice));
        rows
    }

    /// The choices the list shows, by index: all of them, or those that hold the search
    /// text, with the ones that begin with it first.
    fn shown_choices(&self) -> Vec<usize> {
        if self.filter.is_empty() {
            return (0..self.choices.len()).collect();
        }
        let (mut begin, mut hold) = (Vec::new(), Vec::new());
        for (index, choice) in self.choices.iter().enumerate() {
            let label = choice.label.to_lowercase();
            if label.starts_with(&self.filter) {
                begin.push(index);
            } else if label.contains(&self.filter) {
                hold.push(index);
            }
        }
        begin.append(&mut hold);
        begin
    }

    /// Whether the rows can be picked and moved between.
    fn has_rows(&self) -> bool {
        !self.loading && !self.shown_choices().is_empty()
    }

    /// The row the keys start on when the choices change: the first real choice while
    /// the search line holds text, else the chosen choice or the first row.
    fn starting_highlight(&self, cx: &App) -> Option<usize> {
        if !self.has_rows() {
            return None;
        }
        if !self.search_text(cx).is_empty() {
            return Some(usize::from(self.none_label.is_some()));
        }
        self.initial_highlight()
    }

    /// The row the keys start on when the list opens: the chosen choice, or the first row.
    fn initial_highlight(&self) -> Option<usize> {
        if !self.has_rows() {
            return None;
        }
        if let Some(selected) = &self.selected {
            let offset = usize::from(self.none_label.is_some());
            if let Some(index) = self
                .choices
                .iter()
                .position(|choice| &choice.key == selected)
            {
                return Some(offset + index);
            }
        }
        Some(0)
    }

    /// Puts the keys on `row` and asks the next paint to bring it into view.
    fn set_highlight(&mut self, row: Option<usize>) {
        self.highlighted = row;
        self.scroll_to_highlight = row.is_some();
    }

    /// Moves the keys one row up or down, stopping at the ends.
    fn move_highlight(&mut self, up: bool, cx: &mut Context<Self>) {
        let Some(current) = self.highlighted else {
            return;
        };
        let count = self.rows().len();
        if count == 0 {
            return;
        }
        let next = if up {
            current.saturating_sub(1)
        } else {
            (current + 1).min(count - 1)
        };
        if next != current {
            self.set_highlight(Some(next));
            cx.notify();
        }
    }

    /// Moves the keys to the first or last row.
    fn move_to_edge(&mut self, last: bool, cx: &mut Context<Self>) {
        if self.highlighted.is_none() || !self.has_rows() {
            return;
        }
        let next = if last { self.rows().len() - 1 } else { 0 };
        if self.highlighted != Some(next) {
            self.set_highlight(Some(next));
            cx.notify();
        }
    }

    /// Picks the row the keys are on.
    fn pick_highlighted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.highlighted {
            self.pick_row(index, window, cx);
        }
    }

    /// Picks a row: tells the caller, closes the list and keeps the keyboard in the field.
    fn pick_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows();
        let picked = match rows.get(index) {
            Some(Row::NoneChoice) => Some(None),
            Some(Row::Choice(choice)) => self
                .choices
                .get(*choice)
                .map(|choice| Some(choice.key.clone())),
            _ => None,
        };
        let Some(picked) = picked else {
            return;
        };
        self.selected = picked.clone();
        self.open = false;
        self.set_highlight(None);
        self.typed.clear();
        self.last_typed = None;
        self.focus_handle.focus(window, cx);
        cx.emit(PickListEvent::Picked(picked));
        cx.notify();
    }

    /// Closes the list without a pick and tells the caller.
    fn close_without_pick(
        &mut self,
        focus_field: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.open {
            return;
        }
        self.open = false;
        self.set_highlight(None);
        self.typed.clear();
        self.last_typed = None;
        if focus_field {
            self.focus_handle.focus(window, cx);
        }
        cx.emit(PickListEvent::Closed);
        cx.notify();
    }

    /// The first row whose words begin with the typed letters, whatever the case.
    fn matching_row(&self, prefix: &str) -> Option<usize> {
        if !self.has_rows() {
            return None;
        }
        let mut words = Vec::with_capacity(self.choices.len() + 1);
        if let Some(label) = &self.none_label {
            words.push(label.as_ref());
        }
        for choice in &self.choices {
            words.push(choice.label.as_ref());
        }
        first_starting_with(&words, prefix)
    }

    /// Opens or closes the list when the field is clicked.
    fn field_clicked(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if self.open {
            self.close_without_pick(true, window, cx);
        } else {
            self.open_with(window, cx, false);
        }
    }

    /// Closes the list when the pointer goes down anywhere outside it and the field.
    fn clicked_outside(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.open {
            return;
        }
        if let Some(bounds) = self.field_bounds.borrow().as_ref()
            && bounds.contains(&event.position)
        {
            return;
        }
        self.close_without_pick(true, window, cx);
    }

    /// Up moves one row up, or lets a closed field's window have the key.
    fn up(&mut self, _: &PickListMoveUp, _window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            cx.propagate();
        } else if self.open {
            self.move_highlight(true, cx);
        } else {
            cx.propagate();
        }
    }

    /// Down opens a closed list, or moves one row down.
    fn down(&mut self, _: &PickListMoveDown, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            cx.propagate();
        } else if self.open {
            self.move_highlight(false, cx);
        } else {
            self.open_with(window, cx, true);
        }
    }

    /// Home moves to the first row while open.
    fn home(&mut self, _: &PickListMoveToFirst, _window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            cx.propagate();
        } else if self.open {
            self.move_to_edge(false, cx);
        } else {
            cx.propagate();
        }
    }

    /// End moves to the last row while open.
    fn end(&mut self, _: &PickListMoveToLast, _window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            cx.propagate();
        } else if self.open {
            self.move_to_edge(true, cx);
        } else {
            cx.propagate();
        }
    }

    /// Enter opens a closed list, or picks the row the keys are on.
    fn enter(&mut self, _: &PickListEnter, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            cx.propagate();
        } else if self.open {
            self.pick_highlighted(window, cx);
        } else {
            self.open_with(window, cx, true);
        }
    }

    /// Space opens a closed list.
    fn space(&mut self, _: &PickListSpace, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            cx.propagate();
        } else if !self.open {
            self.open_with(window, cx, true);
        }
    }

    /// Esc closes the list, keeps what was chosen and keeps the keyboard in the field.
    fn escape(&mut self, _: &PickListEscape, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            cx.propagate();
        } else if self.open {
            self.close_without_pick(true, window, cx);
        } else {
            cx.propagate();
        }
    }

    /// Types into the search line, or moves to the first choice whose words begin with the
    /// typed letters when there is no search line.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open || self.disabled {
            return;
        }
        let keystroke = &event.keystroke;
        if keystroke.modifiers.platform
            || keystroke.modifiers.control
            || keystroke.modifiers.function
            || keystroke.modifiers.alt
        {
            return;
        }
        let Some(text) = keystroke.key_char.as_deref() else {
            return;
        };
        if text.is_empty() || text.chars().any(char::is_control) {
            return;
        }
        if self.searchable {
            if self.search_handle.is_focused(window) {
                let text = text.to_string();
                self.search
                    .update(cx, |search, cx| search.insert(&text, window, cx));
                cx.stop_propagation();
            }
            return;
        }
        let now = Instant::now();
        let stale = self
            .last_typed
            .is_none_or(|last| now.duration_since(last) > Duration::from_secs(1));
        if stale {
            self.typed.clear();
        }
        let before = self.typed.len();
        for ch in text.chars() {
            if ch.is_alphanumeric() {
                self.typed.extend(ch.to_lowercase());
            } else if ch == ' ' && !self.typed.is_empty() {
                self.typed.push(' ');
            }
        }
        if self.typed.len() != before {
            self.last_typed = Some(now);
            if let Some(index) = self.matching_row(&self.typed) {
                self.set_highlight(Some(index));
                cx.notify();
            }
        }
        cx.stop_propagation();
    }

    /// Home in the search line moves to the first row while the list is open.
    fn search_home(
        &mut self,
        _: &crate::text_input::Home,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open && self.searchable {
            self.move_to_edge(false, cx);
            cx.stop_propagation();
        }
    }

    /// End in the search line moves to the last row while the list is open.
    fn search_end(
        &mut self,
        _: &crate::text_input::End,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open && self.searchable {
            self.move_to_edge(true, cx);
            cx.stop_propagation();
        }
    }
}

/// One row of the open list.
#[derive(Clone, Copy)]
enum Row {
    /// The none choice.
    NoneChoice,
    /// A choice from the caller, by index.
    Choice(usize),
    /// A quiet row that cannot be picked.
    Quiet(&'static str),
}

/// The first word list entry that begins with `prefix`, whatever the case.
fn first_starting_with(words: &[&str], prefix: &str) -> Option<usize> {
    let prefix = prefix.to_lowercase();
    words
        .iter()
        .position(|words| words.to_lowercase().starts_with(&prefix))
}

impl PickList {
    /// Which side of the field the open list has room on.
    fn menu_side(&self, window: &Window) -> Side {
        let rows = self.rows().len().clamp(1, VISIBLE_ROWS);
        let height = rows as f32 * (ROW_HEIGHT + 8.0) + if self.searchable { 32.0 } else { 0.0 };
        let fits_below = self.field_bounds.borrow().as_ref().is_none_or(|bounds| {
            bounds.bottom() + px(4.0 + height) <= window.viewport_size().height
        });
        if fits_below { Side::Below } else { Side::Above }
    }

    /// How wide the open list has to be for the words of all choices.
    fn width_for_words(&self, window: &Window) -> Pixels {
        let words = self.choices.iter().map(|choice| &choice.label);
        let widths = words.map(|words| {
            let run = window.text_style().to_run(words.len());
            let text = window.text_system();
            text.shape_line(words.clone(), px(13.0), &[run], None)
                .width()
        });
        widths.fold(px(0.0), Pixels::max) + px(BESIDE_WORDS)
    }

    /// Draws the open list under the field, or lets it fade away while `open` is false.
    fn render_menu(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        open: bool,
    ) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let field = self
            .field_bounds
            .borrow()
            .as_ref()
            .map(|bounds| bounds.size.width)
            .filter(|width| *width > px(0.0))
            .unwrap_or(px(240.0));
        let (width, most) = (field.min(px(MAX_WIDTH)), field.max(px(MAX_WIDTH)));
        let width = match self.grows {
            true => width.max(self.width_for_words(window).min(most)),
            false => width,
        };
        let rows = self.rows();
        let visible = rows.len().clamp(1, VISIBLE_ROWS);
        let viewport_height = px(visible as f32 * ROW_HEIGHT);
        let mut menu = div()
            .id(("pick-list-menu", cx.entity_id()))
            .flex()
            .flex_col()
            .w(width)
            .p(px(4.0))
            .occlude()
            .bg(colors.raise)
            .border_1()
            .border_color(colors.edge)
            .rounded(px(CORNER_CONTAINER))
            .shadow(vec![
                BoxShadow::new(px(0.0), px(7.0), colors.shade).blur_radius(px(20.0)),
            ])
            .when(open, |this| {
                this.on_mouse_down_out(cx.listener(Self::clicked_outside))
            });
        if self.searchable {
            let search_focused = self.search_handle.is_focused(window);
            let mut search_box = div()
                .flex()
                .items_center()
                .h(px(28.0))
                .mb(px(4.0))
                .px(px(9.0))
                .rounded(px(CORNER_CONTROL))
                .border_1()
                .border_color(if search_focused {
                    colors.focus
                } else {
                    colors.edge
                })
                .bg(colors.field)
                .child(self.search.clone());
            if search_focused {
                search_box = search_box.shadow(vec![
                    BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
                ]);
            }
            menu = menu.child(search_box);
        }
        menu = menu.child(
            uniform_list(
                ("pick-list-rows", cx.entity_id()),
                rows.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                    let rows = this.rows();
                    let selected = this.selected.clone();
                    let highlighted = this.highlighted;
                    let mut items = Vec::with_capacity(range.len());
                    for index in range {
                        let Some(row) = rows.get(index).copied() else {
                            continue;
                        };
                        let is_highlighted = highlighted == Some(index);
                        let words: SharedString = match row {
                            Row::NoneChoice => this.none_label.clone().unwrap_or_default(),
                            Row::Choice(choice) => this
                                .choices
                                .get(choice)
                                .map(|choice| choice.label.clone())
                                .unwrap_or_default(),
                            Row::Quiet(words) => SharedString::from(words),
                        };
                        let is_chosen = match row {
                            Row::Choice(choice) => this.choices.get(choice).is_some_and(|choice| {
                                selected.as_ref().is_some_and(|key| &choice.key == key)
                            }),
                            _ => false,
                        };

                        let mut element = div()
                            .id(("pick-list-row", index))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .w_full()
                            .h(px(ROW_HEIGHT))
                            .px(px(10.0))
                            .rounded(px(CORNER_SMALL))
                            .text_body();
                        match row {
                            Row::Quiet(_) => {
                                element = element.text_color(colors.soft).child(words);
                            }
                            _ => {
                                let words_color = if matches!(row, Row::NoneChoice) {
                                    colors.soft
                                } else {
                                    colors.ink
                                };
                                if is_highlighted {
                                    element = element.bg(colors.pick).text_color(words_color);
                                } else {
                                    element = element
                                        .text_color(words_color)
                                        .hover(move |style| style.bg(colors.pick));
                                }
                                element = element
                                    .child(div().flex_1().min_w_0().truncate().child(words))
                                    .when(is_chosen, |this| {
                                        this.child(
                                            svg()
                                                .data(icons::CHECK)
                                                .flex_none()
                                                .size(px(14.0))
                                                .text_color(colors.ink),
                                        )
                                    });
                                if open {
                                    element = element.cursor_pointer().on_click(cx.listener(
                                        move |this, _, window, cx| this.pick_row(index, window, cx),
                                    ));
                                }
                            }
                        }
                        items.push(element);
                    }
                    items
                }),
            )
            .track_scroll(&self.list_scroll)
            .h(viewport_height)
            .w_full(),
        );
        menu
    }
}

impl Render for PickList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let active = !self.disabled && (self.open || self.focus_handle.is_focused(window));
        let (border, halo) = match (self.bad, active) {
            (true, _) => (colors.bad, colors.bad_fill),
            (false, true) => (colors.focus, colors.halo),
            (false, false) => (colors.edge, colors.halo),
        };

        let chosen_label: Option<SharedString> = self.selected.as_ref().map(|key| {
            self.choices
                .iter()
                .find(|choice| &choice.key == key)
                .map(|choice| choice.label.clone())
                .unwrap_or_else(|| key.clone())
        });
        // In a form with sections, a field that can't be changed is grey like its text fields.
        let shut = self.disabled && self.size == PickListSize::Tall;
        let (ground, off) = match shut {
            true => (colors.shut, colors.soft),
            false => (colors.field, colors.off),
        };
        let (words, words_color) = match &chosen_label {
            Some(label) => (label.clone(), if self.disabled { off } else { colors.ink }),
            None => (
                self.placeholder.clone(),
                if self.disabled { off } else { colors.hint },
            ),
        };

        let mut field = div()
            .id(("pick-list-field", cx.entity_id()))
            .flex()
            .items_center()
            .gap(px(5.0))
            .w_full()
            .h(self.height())
            .px(px(9.0))
            .rounded(px(CORNER_CONTROL))
            .border_1()
            .border_color(border)
            .bg(ground)
            .overflow_hidden()
            .text_body()
            .text_color(colors.ink)
            .when(!self.disabled, |this| {
                this.cursor_pointer()
                    .on_click(cx.listener(Self::field_clicked))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(words_color)
                    .child(words),
            )
            .child(
                svg()
                    .data(icons::CHEVRON_DOWN)
                    .flex_none()
                    .size(px(13.0))
                    .text_color(if self.disabled { off } else { colors.soft }),
            );
        if active {
            field = field.shadow(vec![
                BoxShadow::new(px(0.0), px(0.0), halo).spread_radius(px(3.0)),
            ]);
        }

        let field_bounds = self.field_bounds.clone();
        let mut root = div()
            .id(("pick-list", cx.entity_id()))
            .relative()
            .w_full()
            .text_body()
            .text_color(colors.ink)
            .key_context(if self.open {
                "PickList open"
            } else {
                "PickList closed"
            })
            .when(!self.disabled, |this| this.track_focus(&self.focus_handle))
            .capture_action(cx.listener(Self::search_home))
            .capture_action(cx.listener(Self::search_end))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::space))
            .on_action(cx.listener(Self::escape))
            .on_key_down(cx.listener(Self::key_down))
            .child(field)
            .child(
                canvas(
                    move |bounds, _, _| {
                        *field_bounds.borrow_mut() = Some(bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );

        if self.open && self.scroll_to_highlight {
            self.scroll_to_highlight = false;
            if let Some(index) = self.highlighted {
                self.list_scroll
                    .scroll_to_item(index, ScrollStrategy::Nearest);
            }
        }
        let mut menu_leave = std::mem::take(&mut self.menu);
        if self.open {
            if !menu_leave.is_open() {
                menu_leave.show(());
            }
        } else if menu_leave.is_open() {
            menu_leave.close(cx);
        }
        let side = self.menu_side(window);
        let popup = {
            let this = &*self;
            menu_leave.draw(("pick-list-leave", cx.entity_id()), side, |_, open| {
                this.render_menu(window, cx, open)
            })
        };
        self.menu = menu_leave;
        if let Some(popup) = popup {
            root = root.child(
                deferred(
                    anchored()
                        .attach(
                            Bounds::new(
                                point(px(0.0), -self.height()),
                                size(px(0.0), self.height()),
                            ),
                            Anchor::BottomLeft,
                        )
                        .anchor(Anchor::TopLeft)
                        .position_mode(AnchoredPositionMode::Local)
                        .offset(point(px(0.0), px(4.0)))
                        .snap_to_window()
                        .child(popup),
                )
                .with_priority(1),
            );
        }
        root
    }
}

impl Focusable for PickList {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<PickListEvent> for PickList {}

#[cfg(test)]
mod tests {
    use super::first_starting_with;

    #[test]
    fn typed_letters_move_to_the_first_choice_that_begins_with_them() {
        let words = ["Low", "Medium", "High", "Urgent"];
        assert_eq!(first_starting_with(&words, "lo"), Some(0));
        assert_eq!(first_starting_with(&words, "HI"), Some(2));
        assert_eq!(first_starting_with(&words, "urgent"), Some(3));
        assert_eq!(first_starting_with(&words, "zz"), None);
    }
}
