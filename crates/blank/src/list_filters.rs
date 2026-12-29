//! The row of filters above a list's column names.

use std::{cell::RefCell, rc::Rc};

use blank_core::{ColumnKind, Filter, ListColumn, ValueCount};
use blank_protocol::Values;
use blank_theme::ActiveTheme;
use blank_ui::{
    Button, DatePicker, DatePickerEvent, FieldSize, NumberField, NumberFieldEvent, TextStyles,
    TooltipExt, icons,
    motion::{Leave, QUICK, Side},
    sizes,
};
use gpui::{
    Anchor, AnchoredPositionMode, AnyElement, Bounds, Context, Div, Entity, EventEmitter,
    FocusHandle, Focusable, IntoElement, Pixels, Point, Render, Stateful, Subscription, Window,
    anchored, canvas, deferred, div, point, prelude::*, px,
};

use crate::{
    actions::{Dismiss, ListFilterEscape, MoveDown, MoveUp, OpenRow},
    list_choices::filter_words,
    store::Store,
};

/// The most values a column's pick-list asks for.
const VALUES_LIMIT: u32 = 50;

/// The key of the quiet last row that stands for more values than were shown.
const MORE_KEY: &str = "\u{0}more";

/// One value a filter for a column can keep, with its count.
#[derive(Clone)]
struct ValueRow {
    /// The value as plain text.
    key: String,
    /// The words a person reads.
    words: String,
    /// How many rows hold it.
    count: String,
}

/// The values menu's contents, kept while it fades out.
#[derive(Clone)]
struct ValuesPopup {
    column: String,
    rows: Vec<ValueRow>,
    loading: bool,
    active: Option<usize>,
}

/// What the row of filters tells the list.
#[derive(Clone, PartialEq, Eq)]
pub enum FilterBarEvent {
    /// The person's filters were replaced; a list read follows.
    Filters(Vec<Filter>),
}

impl EventEmitter<FilterBarEvent> for FilterBar {}

/// What the row of filters is asking right now.
enum Choosing {
    /// It offers the columns to filter by.
    Add,
    /// It offers the values of one column to keep, with a tick box for each.
    Values {
        /// The column's own name.
        column: String,
        /// The column's kind.
        kind: ColumnKind,
        /// The values read, or empty while they are still being read.
        rows: Vec<ValueRow>,
        /// Whether the values are still being read.
        loading: bool,
        /// Whether the values menu is open under the picker.
        open: bool,
        /// The value row the keyboard is on.
        active: Option<usize>,
        /// Counts the reads asked for, so an old answer is left out.
        generation: u64,
    },
    /// It offers two days to keep rows between.
    Dates {
        /// The column's own name.
        column: String,
        /// The first day, or none.
        from: Entity<DatePicker>,
        /// The last day, or none.
        to: Entity<DatePicker>,
    },
    /// It offers two numbers to keep rows between.
    Numbers {
        /// The column's own name.
        column: String,
        /// The lowest number, or none.
        from: Entity<NumberField>,
        /// The highest number, or none.
        to: Entity<NumberField>,
    },
}

/// The row of filters above a list's column names.
pub struct FilterBar {
    /// The list's columns, in the order the list shows them.
    columns: Vec<ListColumn>,
    /// The workspace's store, when the window has one.
    store: Option<Entity<Store>>,
    /// The list this row belongs to.
    list_id: String,
    /// The process whose rows are shown, when only one.
    scope: Option<String>,
    /// The filters chosen so far.
    filters: Vec<Filter>,
    /// The words at the far right of the row that say how many rows match.
    count: Option<String>,
    /// What the row is asking right now.
    choosing: Choosing,
    /// Whether the columns menu under `Filter` is open.
    add_open: bool,
    /// The column under the pointer or the keys in that menu.
    add_active: Option<usize>,
    /// Where the `Filter` action stands on screen, for anchoring its menu under it.
    add_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// The keyboard handle of the open columns menu.
    add_focus: FocusHandle,
    /// Where the value picker of the column being chosen stands on screen.
    value_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// The keyboard handle of the open values menu.
    value_focus: FocusHandle,
    /// The subscriptions to the controls of the column being chosen.
    choosing_events: Vec<Subscription>,
    /// The columns menu under `Filter`, while open or fading out.
    add_leave: Leave<()>,
    /// The values menu of the column being chosen, while open or fading out.
    values_leave: Leave<ValuesPopup>,
}

impl FilterBar {
    /// Makes the row for one list, with the columns a person may filter by.
    pub fn new(
        window: &mut Window,
        columns: &[ListColumn],
        list_id: String,
        scope: Option<String>,
        store: Option<Entity<Store>>,
        filters: Vec<Filter>,
        cx: &mut Context<Self>,
    ) -> Self {
        let _ = window;
        Self {
            columns: columns.to_vec(),
            store,
            list_id,
            scope,
            filters,
            count: None,
            choosing: Choosing::Add,
            add_open: false,
            add_active: Some(0),
            add_bounds: Rc::new(RefCell::new(None)),
            add_focus: cx.focus_handle().tab_stop(true),
            value_bounds: Rc::new(RefCell::new(None)),
            value_focus: cx.focus_handle().tab_stop(true),
            choosing_events: Vec::new(),
            add_leave: Leave::new().distance(4.0).appear(4.0, QUICK),
            values_leave: Leave::new().distance(4.0).appear(4.0, QUICK),
        }
    }

    /// Begins asking for what to keep of `column`.
    fn start_column(&mut self, column: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self
            .columns
            .iter()
            .find(|info| info.name == column)
            .map(|info| info.kind)
        else {
            return;
        };
        match kind {
            ColumnKind::Text | ColumnKind::Flag => self.start_values(column, kind, window, cx),
            ColumnKind::Date => self.start_dates(column, window, cx),
            ColumnKind::Number => self.start_numbers(column, window, cx),
        }
    }

    /// Begins asking for the values of a text or yes-or-no column.
    fn start_values(
        &mut self,
        column: &str,
        kind: ColumnKind,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choosing_events.clear();
        self.choosing = Choosing::Values {
            column: column.to_string(),
            kind,
            rows: Vec::new(),
            loading: true,
            open: false,
            active: None,
            generation: 1,
        };
        self.load_values(None, cx);
        cx.notify();
    }

    /// Begins asking for two days of a day column.
    fn start_dates(&mut self, column: &str, window: &mut Window, cx: &mut Context<Self>) {
        let existing = self
            .filters
            .iter()
            .find(|filter| filter.column == column)
            .cloned();
        let from_day = existing.as_ref().and_then(|filter| filter.from.as_deref());
        let to_day = existing.as_ref().and_then(|filter| filter.to.as_deref());
        let today = crate::sheet_edit::today_utc();
        let from = cx.new(|cx| {
            DatePicker::new(window, cx)
                .with_size(FieldSize::Compact)
                .with_today(&today)
                .with_empty_label("From")
                .with_clearable(true)
                .with_day(from_day)
        });
        let to = cx.new(|cx| {
            DatePicker::new(window, cx)
                .with_size(FieldSize::Compact)
                .with_today(&today)
                .with_empty_label("To")
                .with_clearable(true)
                .with_day(to_day)
        });
        let mut events = Vec::new();
        for picker in [&from, &to] {
            events.push(cx.subscribe_in(
                picker,
                window,
                |this: &mut FilterBar, _, event: &DatePickerEvent, _window, cx| {
                    if matches!(event, DatePickerEvent::Picked(_) | DatePickerEvent::Cleared) {
                        this.commit_range(cx);
                    }
                },
            ));
            let handle = picker.focus_handle(cx);
            events.push(cx.on_blur(&handle, window, |this, window, cx| {
                this.commit_if_left(window, cx);
            }));
        }
        self.choosing_events = events;
        self.choosing = Choosing::Dates {
            column: column.to_string(),
            from,
            to,
        };
        cx.notify();
    }

    /// Begins asking for two numbers of a number column.
    fn start_numbers(&mut self, column: &str, window: &mut Window, cx: &mut Context<Self>) {
        let existing = self
            .filters
            .iter()
            .find(|filter| filter.column == column)
            .cloned();
        let from_value = existing.as_ref().and_then(|filter| filter.from.as_deref());
        let to_value = existing.as_ref().and_then(|filter| filter.to.as_deref());
        let from = cx.new(|cx| {
            NumberField::new(window, cx)
                .with_size(FieldSize::Compact)
                .with_placeholder("From")
                .with_value(from_value)
        });
        let to = cx.new(|cx| {
            NumberField::new(window, cx)
                .with_size(FieldSize::Compact)
                .with_placeholder("To")
                .with_value(to_value)
        });
        let mut events = Vec::new();
        for field in [&from, &to] {
            events.push(cx.subscribe_in(
                field,
                window,
                |this: &mut FilterBar, _, event: &NumberFieldEvent, _window, cx| match event {
                    NumberFieldEvent::Submitted(_) => this.commit_range(cx),
                    NumberFieldEvent::Cancelled => this.reset_choosing(cx),
                    NumberFieldEvent::Changed => {}
                },
            ));
            let handle = field.focus_handle(cx);
            events.push(cx.on_blur(&handle, window, |this, window, cx| {
                this.commit_if_left(window, cx);
            }));
        }
        self.choosing_events = events;
        self.choosing = Choosing::Numbers {
            column: column.to_string(),
            from,
            to,
        };
        cx.notify();
    }

    /// Asks the workspace for the different values of the column being chosen, or shows
    /// the ones already given for a picture.
    fn load_values(&mut self, given: Option<(Vec<ValueCount>, bool)>, cx: &mut Context<Self>) {
        let Choosing::Values {
            column,
            kind,
            rows,
            loading,
            active,
            generation,
            ..
        } = &mut self.choosing
        else {
            return;
        };
        if let Some((values, more)) = given {
            *generation += 1;
            *rows = value_rows(*kind, &values, more);
            *loading = false;
            *active = first_value_row(rows);
            cx.notify();
            return;
        }
        let column = column.clone();
        let kind = *kind;
        let asked = self.store.as_ref().and_then(|store| {
            store.read(cx).values(
                &self.list_id,
                &column,
                self.scope.as_deref(),
                VALUES_LIMIT,
                cx,
            )
        });
        let Some(asked) = asked else {
            rows.clear();
            *loading = false;
            *active = None;
            cx.notify();
            return;
        };
        let generation = *generation;
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |this, cx| {
                this.values_arrived(generation, kind, result, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Takes the values of the column being chosen, when they are the ones asked for last.
    fn values_arrived(
        &mut self,
        generation: u64,
        kind: ColumnKind,
        result: anyhow::Result<Values>,
        cx: &mut Context<Self>,
    ) {
        let Choosing::Values {
            rows,
            loading,
            active,
            generation: current,
            ..
        } = &mut self.choosing
        else {
            return;
        };
        if *current != generation {
            return;
        }
        *loading = false;
        match result {
            Ok(answer) => {
                *rows = value_rows(kind, &answer.values, answer.more);
                *active = first_value_row(rows);
            }
            Err(_) => {
                tracing::warn!("the values for a filter could not be read");
                rows.clear();
                *active = None;
            }
        }
        cx.notify();
    }

    /// Ticks or unticks one value of the column being chosen.
    fn value_toggled(&mut self, key: &str, cx: &mut Context<Self>) {
        if key == MORE_KEY {
            return;
        }
        let Choosing::Values { column, .. } = &self.choosing else {
            return;
        };
        let column = column.clone();
        if let Some(position) = self
            .filters
            .iter()
            .position(|filter| filter.column == column)
        {
            let filter = &mut self.filters[position];
            if let Some(index) = filter.keep.iter().position(|kept| kept == key) {
                filter.keep.remove(index);
            } else {
                filter.keep.push(key.to_string());
            }
            if filter.keep.is_empty() && filter.from.is_none() && filter.to.is_none() {
                self.filters.remove(position);
            }
        } else {
            self.filters.push(Filter {
                column,
                keep: vec![key.to_string()],
                from: None,
                to: None,
            });
        }
        cx.emit(FilterBarEvent::Filters(self.filters.clone()));
        cx.notify();
    }

    /// Whether the value `key` of `column` is ticked.
    fn value_kept(&self, column: &str, key: &str) -> bool {
        self.filters
            .iter()
            .find(|filter| filter.column == column)
            .is_some_and(|filter| filter.keep.iter().any(|kept| kept == key))
    }

    /// Opens or closes the values menu under the picker.
    fn toggle_values(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Choosing::Values {
            rows, open, active, ..
        } = &mut self.choosing
        else {
            return;
        };
        *open = !*open;
        if *open {
            if active.is_none() {
                *active = first_value_row(rows);
            }
            let handle = self.value_focus.clone();
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    /// Closes the values menu and keeps the column's picker.
    fn close_values(&mut self, cx: &mut Context<Self>) {
        if let Choosing::Values { open, .. } = &mut self.choosing
            && *open
        {
            *open = false;
            cx.notify();
        }
    }

    /// Closes the values menu when the pointer goes down outside it and its picker.
    fn values_clicked_outside(
        &mut self,
        event: &gpui::MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(bounds) = *self.value_bounds.borrow()
            && bounds.contains(&event.position)
        {
            return;
        }
        self.close_values(cx);
    }

    /// Moves the keys down through the values menu.
    fn values_move(&mut self, down: bool, cx: &mut Context<Self>) {
        let Choosing::Values {
            rows, open, active, ..
        } = &mut self.choosing
        else {
            return;
        };
        if !*open {
            return;
        }
        let pickable: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.key != MORE_KEY)
            .map(|(index, _)| index)
            .collect();
        if pickable.is_empty() {
            return;
        }
        let next = match active.and_then(|current| pickable.iter().position(|&row| row == current))
        {
            Some(position) if down => pickable[(position + 1).min(pickable.len() - 1)],
            Some(position) => pickable[position.saturating_sub(1)],
            None if down => pickable[0],
            None => pickable[pickable.len() - 1],
        };
        if *active != Some(next) {
            *active = Some(next);
            cx.notify();
        }
    }

    /// Sets or replaces the range filter of the column being chosen from its two ends.
    fn commit_range(&mut self, cx: &mut Context<Self>) {
        let (column, from, to) = match &self.choosing {
            Choosing::Dates {
                column, from, to, ..
            } => (column.clone(), from.read(cx).day(), to.read(cx).day()),
            Choosing::Numbers {
                column, from, to, ..
            } => (column.clone(), from.read(cx).value(), to.read(cx).value()),
            _ => return,
        };
        let filter = if from.is_none() && to.is_none() {
            None
        } else {
            Some(Filter {
                column: column.clone(),
                keep: Vec::new(),
                from,
                to,
            })
        };
        let position = self
            .filters
            .iter()
            .position(|existing| existing.column == column);
        let changed = match (filter, position) {
            (None, None) => false,
            (None, Some(position)) => {
                self.filters.remove(position);
                true
            }
            (Some(filter), Some(position)) => {
                if self.filters[position] == filter {
                    false
                } else {
                    self.filters[position] = filter;
                    true
                }
            }
            (Some(filter), None) => {
                self.filters.push(filter);
                true
            }
        };
        if changed {
            cx.emit(FilterBarEvent::Filters(self.filters.clone()));
            cx.notify();
        }
    }

    /// Sets the range filter when the keyboard has left both ends of the pair.
    fn commit_if_left(&mut self, window: &Window, cx: &mut Context<Self>) {
        let still_here = match &self.choosing {
            Choosing::Dates { from, to, .. } => {
                from.focus_handle(cx).is_focused(window) || to.focus_handle(cx).is_focused(window)
            }
            Choosing::Numbers { from, to, .. } => {
                from.focus_handle(cx).is_focused(window) || to.focus_handle(cx).is_focused(window)
            }
            _ => true,
        };
        if !still_here {
            self.commit_range(cx);
        }
    }

    /// Puts `Add a filter` back.
    fn reset_choosing(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.choosing, Choosing::Add) {
            self.choosing = Choosing::Add;
            self.choosing_events.clear();
            cx.notify();
        }
    }

    /// Places the words at the far right of the row that say how many rows match.
    pub fn set_count_words(&mut self, words: Option<String>, cx: &mut Context<Self>) {
        if self.count != words {
            self.count = words;
            cx.notify();
        }
    }

    /// Opens the columns menu under `Filter`.
    fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.choosing = Choosing::Add;
        self.choosing_events.clear();
        self.add_open = true;
        self.add_active = (!self.columns.is_empty()).then_some(0);
        window.focus(&self.add_focus, cx);
        cx.notify();
    }

    /// Closes the columns menu under `Filter`.
    fn close_add(&mut self, cx: &mut Context<Self>) {
        if self.add_open {
            self.add_open = false;
            cx.notify();
        }
    }

    /// Opens the columns menu under `Filter`, or closes it when it is open.
    fn toggle_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.add_open {
            self.close_add(cx);
        } else {
            self.open_add(window, cx);
        }
    }

    /// Opens the list of columns to filter by, for pictures.
    pub fn open_add_for_scene(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_add(window, cx);
    }

    /// Takes the column at `index` from the columns menu.
    fn take_add(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.columns.get(index).map(|column| column.name.clone()) else {
            return;
        };
        self.add_open = false;
        self.start_column(&name, window, cx);
    }

    /// Moves the keys down through the columns menu or the values menu.
    fn add_move_down(&mut self, _: &MoveDown, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.add_open {
            self.values_move(true, cx);
            return;
        }
        if let Some(active) = self.add_active {
            if active + 1 < self.columns.len() {
                self.add_active = Some(active + 1);
                cx.notify();
            }
        } else if !self.columns.is_empty() {
            self.add_active = Some(0);
            cx.notify();
        }
        cx.stop_propagation();
    }

    /// Moves the keys up through the columns menu or the values menu.
    fn add_move_up(&mut self, _: &MoveUp, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.add_open {
            self.values_move(false, cx);
            return;
        }
        if let Some(active) = self.add_active {
            if active > 0 {
                self.add_active = Some(active - 1);
                cx.notify();
            }
        } else if !self.columns.is_empty() {
            self.add_active = Some(self.columns.len() - 1);
            cx.notify();
        }
        cx.stop_propagation();
    }

    /// Takes the column the keys are on in the columns menu, or ticks the value in the
    /// values menu.
    fn add_activate(&mut self, _: &OpenRow, window: &mut Window, cx: &mut Context<Self>) {
        if !self.add_open {
            if let Choosing::Values {
                rows, open, active, ..
            } = &self.choosing
                && *open
                && let Some(row) = active.and_then(|index| rows.get(index))
            {
                let key = row.key.clone();
                self.value_toggled(&key, cx);
            }
            return;
        }
        if let Some(active) = self.add_active {
            self.take_add(active, window, cx);
        }
        cx.stop_propagation();
    }

    /// Closes the columns menu when the pointer goes down outside it and its button.
    fn add_clicked_outside(
        &mut self,
        event: &gpui::MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(bounds) = *self.add_bounds.borrow()
            && bounds.contains(&event.position)
        {
            return;
        }
        self.close_add(cx);
    }

    /// Closes the columns menu with Esc or Dismiss.
    fn add_dismiss(&mut self, _: &Dismiss, _window: &mut Window, cx: &mut Context<Self>) {
        if self.add_open {
            self.close_add(cx);
            cx.stop_propagation();
        } else if matches!(self.choosing, Choosing::Values { open: true, .. }) {
            self.close_values(cx);
            cx.stop_propagation();
        }
    }

    /// Shows the values of `column` open with the given counts, for pictures.
    pub fn show_values_for_scene(
        &mut self,
        window: &mut Window,
        column: &str,
        values: Vec<ValueCount>,
        more: bool,
        cx: &mut Context<Self>,
    ) {
        let kind = self
            .columns
            .iter()
            .find(|info| info.name == column)
            .map(|info| info.kind)
            .unwrap_or(ColumnKind::Text);
        let rows = value_rows(kind, &values, more);
        let active = first_value_row(&rows);
        self.choosing_events.clear();
        self.choosing = Choosing::Values {
            column: column.to_string(),
            kind,
            rows,
            loading: false,
            open: true,
            active,
            generation: 1,
        };
        let handle = self.value_focus.clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Shows the filters chosen elsewhere, such as by a saved view.
    pub fn set_filters(&mut self, filters: Vec<Filter>, cx: &mut Context<Self>) {
        self.filters = filters;
        self.choosing = Choosing::Add;
        self.add_open = false;
        self.choosing_events.clear();
        cx.notify();
    }

    /// Takes the filter at `index` away, and reads the list again.
    fn remove_filter(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.filters.len() {
            self.filters.remove(index);
            cx.emit(FilterBarEvent::Filters(self.filters.clone()));
            cx.notify();
        }
    }

    /// Takes every filter away, and reads the list again.
    fn clear_all(&mut self, cx: &mut Context<Self>) {
        if self.filters.is_empty() {
            return;
        }
        self.filters.clear();
        self.choosing = Choosing::Add;
        self.add_open = false;
        self.choosing_events.clear();
        cx.emit(FilterBarEvent::Filters(self.filters.clone()));
        cx.notify();
    }

    /// Esc gives up asking for a column's values and puts the quiet `Filter` back.
    fn on_escape(&mut self, _: &ListFilterEscape, _window: &mut Window, cx: &mut Context<Self>) {
        if self.add_open {
            self.close_add(cx);
        } else {
            self.reset_choosing(cx);
        }
        cx.stop_propagation();
    }
}

impl FilterBar {
    /// Draws the columns menu under `Filter`, taking nothing while it fades out.
    fn add_menu(&self, open: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let rows = self
            .columns
            .iter()
            .enumerate()
            .map(|(index, column)| {
                let active = self.add_active == Some(index);
                div()
                    .id(("filter-add-row", index))
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(26.0))
                    .px(px(8.0))
                    .rounded(px(sizes::CORNER_SMALL))
                    .text_body()
                    .text_color(colors.ink)
                    .when(active, |this| this.bg(colors.pick))
                    .when(open, |this| {
                        this.cursor_pointer()
                            .hover(move |style| style.bg(colors.pick))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.take_add(index, window, cx)
                            }))
                    })
                    .child(div().min_w_0().truncate().child(column.name.clone()))
            })
            .collect::<Vec<_>>();
        div()
            .id("filter-add-menu")
            .occlude()
            .when(open, |this| {
                this.track_focus(&self.add_focus)
                    .on_mouse_down_out(cx.listener(Self::add_clicked_outside))
            })
            .flex()
            .flex_col()
            .min_w(px(160.0))
            .max_w(px(280.0))
            .p(px(4.0))
            .rounded(px(sizes::CORNER_CONTAINER))
            .bg(colors.raise)
            .border_1()
            .border_color(colors.edge)
            .shadow(vec![
                gpui::BoxShadow::new(px(0.0), px(7.0), colors.shade).blur_radius(px(20.0)),
            ])
            .children(rows)
    }

    /// Draws the values menu, taking nothing while `open` is false.
    fn values_menu(
        &self,
        popup: &ValuesPopup,
        open: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let mut items: Vec<AnyElement> = Vec::new();
        if popup.loading {
            items.push(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(26.0))
                    .px(px(8.0))
                    .text_body()
                    .text_color(colors.soft)
                    .child("Loading")
                    .into_any_element(),
            );
        } else if popup.rows.is_empty() {
            items.push(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(26.0))
                    .px(px(8.0))
                    .text_body()
                    .text_color(colors.soft)
                    .child("Nothing found")
                    .into_any_element(),
            );
        } else {
            for (index, row) in popup.rows.iter().enumerate() {
                if row.key == MORE_KEY {
                    items.push(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .h(px(26.0))
                            .px(px(8.0))
                            .text_body()
                            .text_color(colors.soft)
                            .child(row.words.clone())
                            .into_any_element(),
                    );
                    continue;
                }
                let kept = self.value_kept(&popup.column, &row.key);
                let is_active = popup.active == Some(index);
                let key = row.key.clone();
                let marker = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(15.0))
                    .h(px(15.0))
                    .rounded(px(sizes::CORNER_SMALL))
                    .border_1()
                    .border_color(if kept { colors.main } else { colors.mark })
                    .bg(if kept { colors.main } else { colors.field })
                    .when(kept, |this| {
                        this.child(
                            gpui::svg()
                                .data(icons::CHECK)
                                .flex_none()
                                .size(px(13.0))
                                .text_color(colors.on_main),
                        )
                    });
                items.push(
                    div()
                        .id(("filter-value-row", index))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(8.0))
                        .h(px(26.0))
                        .px(px(8.0))
                        .rounded(px(sizes::CORNER_SMALL))
                        .text_body()
                        .text_color(colors.ink)
                        .when(is_active, |this| this.bg(colors.pick))
                        .when(open, |this| {
                            this.cursor_pointer()
                                .hover(move |style| style.bg(colors.pick))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.value_toggled(&key, cx);
                                }))
                        })
                        .child(marker)
                        .child(div().flex_1().min_w_0().truncate().child(row.words.clone()))
                        .when(!row.count.is_empty(), |this| {
                            this.child(
                                div()
                                    .flex_none()
                                    .text_meta()
                                    .text_color(colors.soft)
                                    .child(row.count.clone()),
                            )
                        })
                        .into_any_element(),
                );
            }
        }
        div()
            .id("filter-values-menu")
            .occlude()
            .when(open, |this| {
                this.track_focus(&self.value_focus)
                    .on_mouse_down_out(cx.listener(Self::values_clicked_outside))
            })
            .flex()
            .flex_col()
            .w(px(160.0))
            .p(px(4.0))
            .rounded(px(sizes::CORNER_CONTAINER))
            .bg(colors.raise)
            .border_1()
            .border_color(colors.edge)
            .shadow(vec![
                gpui::BoxShadow::new(px(0.0), px(7.0), colors.shade).blur_radius(px(20.0)),
            ])
            .children(items)
    }

    /// Where a popup under `bounds` stands: below when it fits, else above.
    fn popup_place(
        window: &Window,
        bounds: Option<Bounds<Pixels>>,
        height: f32,
    ) -> (Side, Point<Pixels>) {
        let Some(bounds) = bounds else {
            return (Side::Below, point(px(0.0), px(4.0)));
        };
        let viewport = window.viewport_size();
        let x = bounds.left();
        let below = bounds.bottom() + px(4.0);
        let above = bounds.top() - px(4.0 + height);
        if below + px(height) <= viewport.height - px(8.0) {
            (Side::Below, point(x, below))
        } else if above >= px(8.0) {
            (Side::Above, point(x, above))
        } else {
            (Side::Below, point(x, below))
        }
    }
}

/// The rows a values menu shows: each value with its count, an empty value as `Empty`,
/// a flag as `Yes` or `No`, and a last row when there are more.
fn value_rows(kind: ColumnKind, values: &[ValueCount], more: bool) -> Vec<ValueRow> {
    let mut rows: Vec<ValueRow> = values
        .iter()
        .map(|entry| {
            let shown = if entry.value.is_empty() {
                "Empty".to_string()
            } else if kind == ColumnKind::Flag && entry.value == "true" {
                "Yes".to_string()
            } else if kind == ColumnKind::Flag && entry.value == "false" {
                "No".to_string()
            } else {
                entry.value.clone()
            };
            ValueRow {
                key: entry.value.clone(),
                words: shown,
                count: entry.count.to_string(),
            }
        })
        .collect();
    if more {
        rows.push(ValueRow {
            key: MORE_KEY.to_string(),
            words: "Search the list to narrow it down".to_string(),
            count: String::new(),
        });
    }
    rows
}

/// The first row of a values menu that can be ticked.
fn first_value_row(rows: &[ValueRow]) -> Option<usize> {
    rows.iter().position(|row| row.key != MORE_KEY)
}

impl Render for FilterBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let mut add_leave = std::mem::take(&mut self.add_leave);
        let mut values_leave = std::mem::take(&mut self.values_leave);
        if self.add_open {
            if !add_leave.is_open() {
                add_leave.show(());
            }
        } else if add_leave.is_open() {
            add_leave.close(cx);
        }
        let values_now = match &self.choosing {
            Choosing::Values {
                column,
                rows,
                loading,
                open,
                active,
                ..
            } => Some((
                ValuesPopup {
                    column: column.clone(),
                    rows: rows.clone(),
                    loading: *loading,
                    active: *active,
                },
                *open,
            )),
            _ => None,
        };
        match &values_now {
            Some((popup, true)) => values_leave.show(popup.clone()),
            _ => {
                if values_leave.is_open() {
                    values_leave.close(cx);
                }
            }
        }
        let mut left = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .flex_1()
            .min_w_0();
        for (index, filter) in self.filters.iter().enumerate() {
            let kind = self
                .columns
                .iter()
                .find(|column| column.name == filter.column)
                .map(|column| column.kind)
                .unwrap_or(ColumnKind::Text);
            let words = filter_words(filter, kind);
            let (column, value) = match words.split_once(": ") {
                Some((column, value)) => (format!("{column}:"), value.to_string()),
                None => (String::new(), words),
            };
            let cross = div()
                .id(("filter-remove", index))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(px(22.0))
                .h(px(22.0))
                .rounded(px(sizes::CORNER_SMALL))
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .text_color(colors.soft)
                .hover(move |style| style.bg(colors.fill).text_color(colors.ink))
                .focus(move |style| style.bg(colors.fill).text_color(colors.ink))
                .on_click(cx.listener(move |this, _, _, cx| this.remove_filter(index, cx)))
                .on_action(
                    cx.listener(move |this, _: &OpenRow, _, cx| this.remove_filter(index, cx)),
                )
                .with_tooltip("Remove")
                .child(
                    gpui::svg()
                        .data(icons::X)
                        .flex_none()
                        .size(px(9.0))
                        .text_color(colors.soft),
                );
            let mut chip = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.0))
                .h(px(sizes::CONTROL_HEIGHT))
                .pl(px(10.0))
                .pr(px(3.0))
                .border_1()
                .border_color(colors.edge)
                .rounded(px(sizes::CORNER_CONTROL))
                .text_body();
            if !column.is_empty() {
                chip = chip.child(div().text_color(colors.soft).child(column));
            }
            left = left.child(
                chip.child(div().text_strong().text_color(colors.ink).child(value))
                    .child(cross),
            );
        }
        let cells: Vec<AnyElement> = match &self.choosing {
            Choosing::Add => {
                let bounds_cell = self.add_bounds.clone();
                let action = div()
                    .flex_none()
                    .h(px(sizes::CONTROL_HEIGHT))
                    .child(
                        Button::new("filter-add", "Filter")
                            .quiet()
                            .icon(icons::PLUS)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.toggle_add(window, cx)),
                            ),
                    )
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                *bounds_cell.borrow_mut() = Some(bounds);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    );
                let mut wrapper = div().relative().flex_none().child(action);
                let height = self.columns.len() as f32 * 26.0 + 8.0;
                if self.add_bounds.borrow().is_none() {
                    let entity = cx.entity().downgrade();
                    window.defer(cx, move |_window, cx| {
                        entity.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
                let (side, position) = Self::popup_place(window, *self.add_bounds.borrow(), height);
                if let Some(menu) =
                    add_leave.draw("filter-add-leave", side, |_, open| self.add_menu(open, cx))
                {
                    wrapper = wrapper.child(
                        deferred(
                            anchored()
                                .position_mode(AnchoredPositionMode::Window)
                                .anchor(Anchor::TopLeft)
                                .position(position)
                                .snap_to_window_with_margin(px(8.0))
                                .child(menu),
                        )
                        .with_priority(100),
                    );
                }
                vec![wrapper.into_any_element()]
            }
            Choosing::Values { column, open, .. } => {
                let bounds_cell = self.value_bounds.clone();
                let is_open = *open;
                let field = div()
                    .id("filter-values-field")
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .w(px(160.0))
                    .h(px(sizes::CONTROL_HEIGHT))
                    .px(px(9.0))
                    .rounded(px(sizes::CORNER_CONTROL))
                    .border_1()
                    .border_color(if is_open { colors.focus } else { colors.edge })
                    .when(is_open, |this| {
                        this.shadow(vec![
                            gpui::BoxShadow::new(px(0.0), px(0.0), colors.halo)
                                .spread_radius(px(3.0)),
                        ])
                    })
                    .bg(colors.field)
                    .overflow_hidden()
                    .text_body()
                    .text_color(colors.ink)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_values(window, cx)))
                    .child(div().min_w(px(0.0)).truncate().child(column.clone()))
                    .child(
                        gpui::svg()
                            .data(icons::CHEVRON_DOWN)
                            .flex_none()
                            .size(px(12.0))
                            .text_color(colors.soft),
                    );
                let mut wrapper = div().relative().flex_none().child(field).child(
                    canvas(
                        move |bounds, _, _| {
                            *bounds_cell.borrow_mut() = Some(bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                );
                if self.value_bounds.borrow().is_none() {
                    let entity = cx.entity().downgrade();
                    window.defer(cx, move |_window, cx| {
                        entity.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
                let height = match &values_now {
                    Some((popup, _)) => {
                        let count = if popup.loading || popup.rows.is_empty() {
                            1
                        } else {
                            popup.rows.len()
                        };
                        count as f32 * 26.0 + 8.0
                    }
                    None => 34.0,
                };
                let (side, position) =
                    Self::popup_place(window, *self.value_bounds.borrow(), height);
                if let Some(menu) = values_leave.draw("filter-values-leave", side, |popup, open| {
                    self.values_menu(popup, open, cx)
                }) {
                    wrapper = wrapper.child(
                        deferred(
                            anchored()
                                .position_mode(AnchoredPositionMode::Window)
                                .anchor(Anchor::TopLeft)
                                .position(position)
                                .snap_to_window_with_margin(px(8.0))
                                .child(menu),
                        )
                        .with_priority(100),
                    );
                }
                vec![wrapper.into_any_element()]
            }
            Choosing::Dates { from, to, .. } => vec![
                div().w(px(168.0)).child(from.clone()).into_any_element(),
                div().w(px(168.0)).child(to.clone()).into_any_element(),
            ],
            Choosing::Numbers { from, to, .. } => vec![
                div().w(px(128.0)).child(from.clone()).into_any_element(),
                div().w(px(128.0)).child(to.clone()).into_any_element(),
            ],
        };
        self.add_leave = add_leave;
        self.values_leave = values_leave;
        left = left.children(cells);
        let mut root = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .min_h(px(sizes::CONTROL_HEIGHT))
            .w_full()
            .px(px(26.0))
            .pb(px(14.0))
            .text_body()
            .key_context("ListFilters")
            .on_action(cx.listener(Self::on_escape))
            .on_action(cx.listener(Self::add_move_down))
            .on_action(cx.listener(Self::add_move_up))
            .on_action(cx.listener(Self::add_activate))
            .on_action(cx.listener(Self::add_dismiss))
            .child(left);
        if !self.filters.is_empty() {
            root = root.child(
                div().flex_none().child(
                    Button::new("filter-clear-all", "Clear all")
                        .text()
                        .on_click(cx.listener(|this, _, _, cx| this.clear_all(cx))),
                ),
            );
        }
        if let Some(count) = &self.count {
            root = root.child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(count.clone()),
            );
        }
        root
    }
}
