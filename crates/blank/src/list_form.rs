//! The short form, opened in place in a list, for adding a row by hand.

use std::time::Duration;

use blank_core::{ColumnRoom, FieldKind, FieldSpec, Json, JsonMap, Origin, parse_json};
use blank_protocol::{Changed, Choice, Options};
use blank_theme::ActiveTheme;
use blank_ui::{
    Button, DatePicker, DatePickerEvent, FieldSize, LongTextInput, LongTextInputEvent, NumberField,
    NumberFieldEvent, PickChoice, PickList, PickListEvent, TextInput, TextInputEvent, TextStyles,
    TickBox, TickBoxEvent, sizes,
};
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    Render, SharedString, Subscription, Task, Window, div, prelude::*, px, relative,
};

use crate::{
    actions::{Dismiss, FormActivate, FormNext, FormPrev},
    store::Store,
};

/// How long after the last change to a link's search line its rows are read again.
const LINK_DEBOUNCE: Duration = Duration::from_millis(200);

/// The most rows a link offers at once.
const LINK_LIMIT: u32 = 50;

/// The room between two columns the form's fields sit under.
const COLUMN_GAP: f32 = 14.0;

/// The room between fields and between rows of the AI's form layout.
const FORM_GAP: f32 = 12.0;

/// What a list's width has more than the cells of a form in it, in pixels: the room beside the
/// form, and its edges.
const LIST_EDGES: f32 = 52.0;

/// The least width a field needs to be read and written in, in pixels.
fn field_least(kind: FieldKind) -> f32 {
    match kind {
        FieldKind::Flag => 0.0,
        FieldKind::Date => 132.0,
        // A day and a time stand beside each other.
        FieldKind::Moment => 240.0,
        _ => 110.0,
    }
}

/// What the new-row form tells the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormEvent {
    /// The row was added. Carries the id of the change that undoes it.
    Added { change: Option<i64> },
    /// The list closed the form without adding a row.
    Closed,
}

impl EventEmitter<FormEvent> for NewRowForm {}

/// Where a link pick-list's rows stand.
#[derive(Default)]
pub(crate) struct LinkFeed {
    /// The rows last read.
    pub(crate) choices: Vec<Choice>,
    /// Whether the open list is laid over the window right now.
    pub(crate) open: bool,
    /// Counts the reads asked for, so an old answer is left out.
    pub(crate) generation: u64,
    /// The pending read after a change to the search line.
    pub(crate) debounce: Option<Task<()>>,
    /// The words in the search line.
    pub(crate) search_text: String,
    /// The stored key of the chosen row.
    pub(crate) chosen: Option<Json>,
    /// The key text of the chosen row.
    pub(crate) chosen_text: Option<String>,
}

impl LinkFeed {
    /// The choices the pick-list shows for the rows read.
    pub(crate) fn pick_choices(&self) -> Vec<PickChoice> {
        self.choices
            .iter()
            .map(|choice| PickChoice::new(key_text(&choice.key), choice.label.clone()))
            .collect()
    }

    /// Notes the row picked, by its key text, or none.
    pub(crate) fn choose(&mut self, picked: Option<&str>) {
        match picked {
            Some(text) => {
                let key = self
                    .choices
                    .iter()
                    .find(|choice| key_text(&choice.key) == text)
                    .map(|choice| choice.key.clone())
                    .unwrap_or_else(|| Json::String(text.to_string()));
                self.chosen = Some(key);
                self.chosen_text = Some(text.to_string());
            }
            None => {
                self.chosen = None;
                self.chosen_text = None;
            }
        }
    }
}

/// The text a choice's key goes by while it is held in a pick-list.
pub(crate) fn key_text(key: &Json) -> String {
    match key {
        Json::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// One field in a row of the new-row form's layout.
#[derive(Clone, Debug, PartialEq)]
struct PlannedField {
    column: String,
    label: Option<String>,
    width: Option<f32>,
    grow: Option<f32>,
    lines: Option<u32>,
}

/// The AI's layout of the new-row form: rows of fields, top to bottom.
#[derive(Clone, Debug, Default, PartialEq)]
struct FormLayout {
    rows: Vec<Vec<PlannedField>>,
}

fn positive(value: Option<&Json>) -> Option<f32> {
    match value? {
        Json::Number(number) => number
            .as_f64()
            .map(|value| value as f32)
            .filter(|value| value.is_finite() && *value > 0.0),
        _ => None,
    }
}

fn line_count(value: Option<&Json>) -> Option<u32> {
    match value? {
        Json::Number(number) => number
            .as_f64()
            .filter(|value| value.is_finite() && *value >= 1.0)
            .map(|value| (value.round() as u32).min(20)),
        _ => None,
    }
}

/// Reads the form layout leniently: a bad item or row is left out and the rest is drawn.
fn read_form_layout(value: &Json) -> Option<FormLayout> {
    let Json::Array(rows) = value else {
        return None;
    };
    let mut planned = Vec::new();
    for row in rows {
        let Json::Array(items) = row else {
            continue;
        };
        let mut fields = Vec::new();
        for item in items {
            let Json::Object(item) = item else {
                continue;
            };
            let Some(Json::String(column)) = item.get("column") else {
                continue;
            };
            if column.is_empty() {
                continue;
            }
            let label = match item.get("label") {
                Some(Json::String(label)) if !label.trim().is_empty() => {
                    Some(label.trim().to_string())
                }
                _ => None,
            };
            fields.push(PlannedField {
                column: column.clone(),
                label,
                width: positive(item.get("width")),
                grow: positive(item.get("grow")),
                lines: line_count(item.get("lines")),
            });
        }
        if !fields.is_empty() {
            planned.push(fields);
        }
    }
    Some(FormLayout { rows: planned })
}

/// One control in the new-row form.
enum FormControl {
    /// A one-line text field, with its wrapper's tab stop.
    Text {
        input: Entity<TextInput>,
        tab: FocusHandle,
    },
    /// A multi-line text field.
    LongText { input: Entity<LongTextInput> },
    /// A number, money or percent field.
    Number { input: Entity<NumberField> },
    /// A day picked from a month.
    Date { picker: Entity<DatePicker> },
    /// A day and a time.
    Moment {
        picker: Entity<DatePicker>,
        time: Entity<TextInput>,
        time_tab: FocusHandle,
    },
    /// A yes or no tick.
    Flag { tick: Entity<TickBox> },
    /// One of a fixed set of choices.
    Choice { pick: Entity<PickList> },
    /// A row of another table.
    Link {
        pick: Entity<PickList>,
        feed: LinkFeed,
    },
}

/// What a control held, so it can be made again switched off or on.
enum FieldSnapshot {
    Text(String),
    LongText(String),
    Number(String),
    Date(Option<String>),
    Moment {
        day: Option<String>,
        time: String,
    },
    Flag(bool),
    Choice(Option<String>),
    Link {
        chosen: Option<Json>,
        chosen_text: Option<String>,
        choices: Vec<Choice>,
    },
}

/// One field of the new-row form.
struct FormField {
    /// The column's name in the list's view, which a layout names it by.
    key: String,
    /// The words above the field.
    label: String,
    /// What the form writes for it.
    spec: FieldSpec,
    /// The control a person uses.
    control: FormControl,
    /// How many lines a field of several lines has, when the AI gave it.
    lines: Option<u32>,
    /// Whether a needed value was left empty when Add was pressed.
    missing: bool,
}

/// A place the keyboard can stand in the form.
struct FocusTarget {
    /// The handle to look at to see whether the keyboard is in this place.
    anchor: FocusHandle,
    /// The handle to give the keyboard to.
    target: FocusHandle,
}

/// One column of the list a form sits under, and the field that stands under it.
pub struct FormSlot {
    /// The field shown under this column, if the column can be edited.
    pub field: Option<usize>,
    /// How wide the list gives this column.
    pub room: ColumnRoom,
    /// The least width the list gives it, in pixels.
    pub least: f32,
}

/// The short form for adding a row by hand, shown in place in a list.
pub struct NewRowForm {
    /// The table a new row is added to.
    table: String,
    /// The list this form names as the origin of its change.
    origin: Origin,
    /// The origin a link field's options are asked with, when it differs from `origin`.
    options_origin: Option<Origin>,
    /// Columns and values every row added by this form also gets.
    fixed: JsonMap<String, Json>,
    /// The workspace's store, when the window has one.
    store: Option<Entity<Store>>,
    /// The fields, in the order the list shows their columns.
    fields: Vec<FormField>,
    /// The AI's layout of the fields, when the list's comment gave one.
    layout: Option<FormLayout>,
    /// The shown columns the fields stand under, when the form sits in a list.
    slots: Option<Vec<FormSlot>>,
    /// How wide the list is that the form sits in, in pixels.
    list_width: f32,
    /// The tab stop of the filled button.
    add_focus: FocusHandle,
    /// The tab stop of the text button.
    cancel_focus: FocusHandle,
    /// Which focus target takes the keyboard on the next draw.
    focus_target: Option<usize>,
    /// Why the row was not added, when it was not.
    refusal: Option<String>,
    /// Whether the row is being saved right now.
    saving: bool,
    /// Whether the controls were last made switched off.
    controls_disabled: bool,
    /// Whether a person changed any value since the form opened.
    touched: bool,
    /// How many value changes made by the picture tool are still to be left out.
    ignore_changes: usize,
    /// Field event subscriptions.
    _subscriptions: Vec<Subscription>,
    /// Wrapper focus subscriptions for text fields.
    _focus_links: Vec<Subscription>,
}

impl NewRowForm {
    /// Builds a form for one row of `table`, with one field for each label and spec.
    pub fn new(
        window: &mut Window,
        origin: Origin,
        table: String,
        fields: Vec<(String, FieldSpec)>,
        store: Option<Entity<Store>>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(window, origin, table, fields, None, store, cx)
    }

    /// Builds a form whose fields sit in the AI's rows of the list's comment.
    pub fn new_with_layout(
        window: &mut Window,
        origin: Origin,
        table: String,
        fields: Vec<(String, FieldSpec)>,
        layout: Json,
        store: Option<Entity<Store>>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(window, origin, table, fields, Some(layout), store, cx)
    }

    /// Builds a form for one row, with the AI's layout when the comment gave one.
    fn build(
        window: &mut Window,
        origin: Origin,
        table: String,
        fields: Vec<(String, FieldSpec)>,
        layout: Option<Json>,
        store: Option<Entity<Store>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let fields: Vec<(String, FieldSpec)> = fields
            .into_iter()
            .filter(|(_, spec)| spec.kind != FieldKind::File)
            .collect();
        let today = store
            .as_ref()
            .and_then(|store| store.read(cx).date().map(str::to_string))
            .unwrap_or_default();
        let layout = layout.as_ref().and_then(read_form_layout);
        let keys: Vec<String> = fields.iter().map(|(label, _)| label.clone()).collect();
        let mut labels = keys.clone();
        let mut line_counts = vec![None; fields.len()];
        if let Some(layout) = &layout {
            let mut planned = vec![false; fields.len()];
            for item in layout.rows.iter().flatten() {
                let Some(index) = keys
                    .iter()
                    .enumerate()
                    .position(|(index, key)| !planned[index] && key == &item.column)
                else {
                    continue;
                };
                planned[index] = true;
                if let Some(label) = &item.label {
                    labels[index] = label.clone();
                }
                line_counts[index] = item.lines;
            }
        }
        let mut form = Self {
            table,
            origin,
            options_origin: None,
            fixed: JsonMap::new(),
            store,
            fields: Vec::with_capacity(fields.len()),
            layout,
            slots: None,
            list_width: 0.0,
            add_focus: cx.focus_handle().tab_stop(true),
            cancel_focus: cx.focus_handle().tab_stop(true),
            focus_target: Some(0),
            refusal: None,
            saving: false,
            controls_disabled: false,
            touched: false,
            ignore_changes: 0,
            _subscriptions: Vec::new(),
            _focus_links: Vec::new(),
        };
        for (index, (key, spec)) in fields.into_iter().enumerate() {
            let label = labels[index].clone();
            let lines = line_counts[index];
            let (control, mut subscriptions, mut focus_links) =
                make_control(index, &spec, &today, false, None, lines, window, cx);
            form._subscriptions.append(&mut subscriptions);
            form._focus_links.append(&mut focus_links);
            form.fields.push(FormField {
                key,
                label,
                spec,
                control,
                lines,
                missing: false,
            });
        }
        form
    }

    /// Asks a link field's options with a different origin than the change's.
    pub fn with_options_origin(mut self, origin: Origin) -> Self {
        self.options_origin = Some(origin);
        self
    }

    /// Adds columns and values every row this form inserts also gets.
    pub fn with_fixed(mut self, fixed: JsonMap<String, Json>) -> Self {
        self.fixed = fixed;
        self
    }

    /// Places the form's fields under these columns of a list.
    pub fn with_slots(mut self, slots: Vec<FormSlot>) -> Self {
        self.slots = Some(slots);
        self
    }

    /// Says how wide the list is now.
    pub fn set_list_width(&mut self, width: f32) {
        self.list_width = width;
    }

    /// The least width of the cell under a column, in pixels.
    fn slot_least(&self, slot: &FormSlot) -> f32 {
        let field = slot.field.and_then(|index| self.fields.get(index));
        field.map_or(slot.least, |field| {
            slot.least.max(field_least(field.spec.kind))
        })
    }

    /// The columns the fields stand under. `None` where the fields find no room there.
    fn slots_with_room(&self) -> Option<&[FormSlot]> {
        let slots = self.slots.as_deref()?;
        let least: f32 = slots.iter().map(|slot| self.slot_least(slot)).sum();
        let gaps = COLUMN_GAP * slots.len().saturating_sub(1) as f32;
        (least + gaps <= self.list_width - LIST_EDGES).then_some(slots)
    }

    /// Starts the named fields with these values, as if a person had picked or typed them.
    /// A name the form does not have, or a value a field cannot hold, is left out.
    pub fn start_fields(&mut self, values: &[(&str, &str)], cx: &mut Context<Self>) {
        for (name, value) in values {
            let Some(field) = self.fields.iter_mut().find(|field| field.key == *name) else {
                continue;
            };
            if let Some(snapshot) = starting_snapshot(&field.spec, value) {
                apply_snapshot(&mut field.control, snapshot, cx);
            }
        }
        self.touched = false;
        self.focus_target = Some(self.start_target(cx));
        cx.notify();
    }

    /// Whether a person has changed nothing since the form opened, leaving it as it was
    /// given, with no value typed or picked.
    pub fn is_untouched(&self) -> bool {
        !self.touched
    }

    /// Gives the keyboard to the first field with no value yet, or the first field.
    pub fn focus_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_target = None;
        let index = self.start_target(cx);
        if let Some(target) = self
            .tab_order(cx)
            .get(index)
            .map(|place| place.target.clone())
        {
            window.focus(&target, cx);
        }
    }

    /// Closes the form without changing anything.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(FormEvent::Closed);
    }

    /// Sends one insert for the fields that were filled in.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.refusal = None;
        let values: Vec<Option<Json>> = self
            .fields
            .iter()
            .map(|field| field_value(field, cx))
            .collect();
        let mut first_missing = None;
        for (index, field) in self.fields.iter_mut().enumerate() {
            field.missing = field.spec.required && values[index].is_none();
            if field.missing && first_missing.is_none() {
                first_missing = Some(index);
            }
        }
        if let Some(index) = first_missing {
            self.focus_target = Some(self.target_of_field(index));
            cx.notify();
            return;
        }
        let mut row = JsonMap::new();
        for (field, value) in self.fields.iter().zip(values) {
            if let Some(value) = value {
                row.insert(field.spec.column.clone(), value);
            }
        }
        for (column, value) in &self.fixed {
            row.insert(column.clone(), value.clone());
        }
        let mut change = JsonMap::new();
        change.insert("op".to_string(), Json::String("insert".to_string()));
        change.insert("table".to_string(), Json::String(self.table.clone()));
        change.insert("row".to_string(), Json::Object(row));
        let change = Json::Object(change);
        self.saving = true;
        cx.notify();
        let Some(asked) = self
            .store
            .as_ref()
            .and_then(|store| store.read(cx).change(self.origin.clone(), vec![change], cx))
        else {
            self.save_finished(Err(anyhow::anyhow!("the workspace is not open")), cx);
            return;
        };
        let _ = window;
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |this, cx| this.save_finished(result, cx))
                .ok();
        })
        .detach();
    }

    /// Takes how saving the row went.
    fn save_finished(&mut self, result: anyhow::Result<Changed>, cx: &mut Context<Self>) {
        match result {
            Ok(changed) if changed.done => {
                self.saving = false;
                cx.emit(FormEvent::Added {
                    change: changed.change,
                });
            }
            Ok(changed) => {
                tracing::info!("a new row was refused");
                self.saving = false;
                self.refusal = Some(changed.refusal.unwrap_or_else(|| {
                    "This could not be saved, and nothing was changed.".to_string()
                }));
                self.focus_target = Some(0);
                cx.notify();
            }
            Err(_) => {
                tracing::warn!("a new row could not be added");
                self.saving = false;
                self.refusal = Some("Blank could not add this. Nothing was changed.".to_string());
                self.focus_target = Some(0);
                cx.notify();
            }
        }
    }

    /// Remembers that a person changed a value, so a refusal or needed note goes away.
    fn value_changed(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.ignore_changes > 0 {
            self.ignore_changes -= 1;
            return;
        }
        self.touched = true;
        let missing_cleared = if let Some(field) = self.fields.get_mut(index) {
            let had = field.missing;
            field.missing = false;
            had
        } else {
            false
        };
        if missing_cleared || self.refusal.is_some() {
            self.refusal = None;
            cx.notify();
        }
    }

    /// Which place in the tab order a field starts at.
    fn target_of_field(&self, field_index: usize) -> usize {
        let mut target = 0;
        for field in self.fields.iter().take(field_index) {
            target += match field.control {
                FormControl::Moment { .. } => 2,
                _ => 1,
            };
        }
        target
    }

    /// The tab stop of the first field with no value yet, or of the first field when all
    /// have a value.
    fn start_target(&self, cx: &App) -> usize {
        let field = self
            .fields
            .iter()
            .position(|field| !field_has_value(field, cx))
            .unwrap_or(0);
        self.target_of_field(field)
    }

    /// Makes every control again, switched off when `disabled` is true, keeping its value.
    fn rebuild_controls(&mut self, disabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        let today = self
            .store
            .as_ref()
            .and_then(|store| store.read(cx).date().map(str::to_string))
            .unwrap_or_default();
        let snapshots: Vec<FieldSnapshot> = self
            .fields
            .iter()
            .map(|field| snapshot_control(&field.control, cx))
            .collect();
        self._subscriptions.clear();
        self._focus_links.clear();
        for (index, (field, snapshot)) in self.fields.iter_mut().zip(snapshots).enumerate() {
            let (control, mut subscriptions, mut focus_links) = make_control(
                index,
                &field.spec,
                &today,
                disabled,
                Some(snapshot),
                field.lines,
                window,
                cx,
            );
            self._subscriptions.append(&mut subscriptions);
            self._focus_links.append(&mut focus_links);
            field.control = control;
        }
    }

    /// Fills the field that writes `column` with `value`, for pictures and tests.
    pub fn fill_for_scene(&mut self, column: &str, value: &str, cx: &mut Context<Self>) {
        let Some(field) = self
            .fields
            .iter_mut()
            .find(|field| field.spec.column == column)
        else {
            return;
        };
        let mut ignore = 0;
        match &mut field.control {
            FormControl::Text { input, .. } => {
                if input.read(cx).text() != value {
                    ignore += 1;
                }
                input.update(cx, |input, cx| input.set_text(value, cx));
            }
            FormControl::LongText { input } => {
                if input.read(cx).text() != value {
                    ignore += 1;
                }
                input.update(cx, |input, cx| input.set_text(value, cx));
            }
            FormControl::Number { input } => {
                if input.read(cx).text() != value {
                    ignore += 1;
                }
                input.update(cx, |input, cx| {
                    input.set_value((!value.is_empty()).then_some(value), cx)
                });
            }
            FormControl::Date { picker } => {
                picker.update(cx, |picker, cx| {
                    picker.set_day((!value.is_empty()).then_some(value), cx)
                });
            }
            FormControl::Moment { picker, .. } => {
                picker.update(cx, |picker, cx| {
                    picker.set_day((!value.is_empty()).then_some(value), cx)
                });
            }
            FormControl::Flag { tick } => {
                tick.update(cx, |tick, cx| tick.set_ticked(value == "true", cx));
            }
            FormControl::Choice { pick } => {
                pick.update(cx, |pick, cx| {
                    pick.set_chosen(
                        (!value.is_empty()).then(|| SharedString::from(value.to_string())),
                        cx,
                    )
                });
            }
            FormControl::Link { pick, feed } => {
                feed.choose((!value.is_empty()).then_some(value));
                pick.update(cx, |pick, cx| {
                    pick.set_chosen(
                        (!value.is_empty()).then(|| SharedString::from(value.to_string())),
                        cx,
                    )
                });
            }
        }
        self.ignore_changes += ignore;
        cx.notify();
    }

    /// Shows a refusal over the buttons, for pictures and tests.
    pub fn show_refusal(&mut self, words: impl Into<String>, cx: &mut Context<Self>) {
        self.refusal = Some(words.into());
        cx.notify();
    }

    /// Marks the field that writes `column` as needing a value, for pictures and tests.
    pub fn mark_missing(&mut self, column: &str, cx: &mut Context<Self>) {
        if let Some(field) = self
            .fields
            .iter_mut()
            .find(|field| field.spec.column == column)
        {
            field.missing = true;
            cx.notify();
        }
    }

    /// Notes that the pick-list of a link opened or closed.
    fn link_pick_changed(&mut self, index: usize, open: bool, cx: &mut Context<Self>) {
        let Some(field) = self.fields.get_mut(index) else {
            return;
        };
        let FormControl::Link { feed, .. } = &mut field.control else {
            return;
        };
        if feed.open == open {
            return;
        }
        feed.open = open;
        if open {
            self.load_link_options(index, None, cx);
        }
    }

    /// Takes a pick or a change to the search line of a link field.
    fn link_event(&mut self, index: usize, event: &PickListEvent, cx: &mut Context<Self>) {
        match event {
            PickListEvent::Picked(picked) => {
                if let Some(field) = self.fields.get_mut(index)
                    && let FormControl::Link { feed, .. } = &mut field.control
                {
                    feed.choose(picked.as_deref());
                }
                self.value_changed(index, cx);
            }
            PickListEvent::SearchChanged(text) => {
                if let Some(field) = self.fields.get_mut(index)
                    && let FormControl::Link { feed, .. } = &mut field.control
                {
                    feed.search_text = text.clone();
                }
                self.schedule_link_search(index, cx);
            }
            PickListEvent::Closed => {}
        }
    }

    /// Reads the rows a link offers again, 200 ms after the search line last changed.
    fn schedule_link_search(&mut self, index: usize, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LINK_DEBOUNCE).await;
            this.update(cx, |this, cx| {
                let search = match this.fields.get(index).map(|field| &field.control) {
                    Some(FormControl::Link { feed, .. }) if !feed.search_text.is_empty() => {
                        Some(feed.search_text.clone())
                    }
                    _ => None,
                };
                this.load_link_options(index, search, cx);
            })
            .ok();
        });
        if let Some(field) = self.fields.get_mut(index)
            && let FormControl::Link { feed, .. } = &mut field.control
        {
            feed.debounce = Some(task);
        }
    }

    /// Asks the workspace for the rows a link column can point at.
    fn load_link_options(&mut self, index: usize, search: Option<String>, cx: &mut Context<Self>) {
        let Some(field) = self.fields.get_mut(index) else {
            return;
        };
        let FormField { spec, control, .. } = field;
        let FormControl::Link { pick, feed } = control else {
            return;
        };
        feed.generation += 1;
        let generation = feed.generation;
        let pick = pick.clone();
        let column = spec.column.clone();
        let store = self.store.clone();
        let origin = self
            .options_origin
            .clone()
            .unwrap_or_else(|| self.origin.clone());
        let table = self.table.clone();
        pick.update(cx, |pick, cx| pick.set_loading(true, cx));
        let asked = store.as_ref().and_then(|store| {
            store
                .read(cx)
                .options(origin, table, column, search, LINK_LIMIT, cx)
        });
        let Some(asked) = asked else {
            self.link_options_arrived(
                index,
                generation,
                Ok(Options {
                    options: Vec::new(),
                    more: false,
                }),
                cx,
            );
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |this, cx| {
                this.link_options_arrived(index, generation, result, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Takes the rows a link column can point at, when they are the ones asked for last.
    fn link_options_arrived(
        &mut self,
        index: usize,
        generation: u64,
        result: anyhow::Result<Options>,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.fields.get_mut(index) else {
            return;
        };
        let FormField { control, .. } = field;
        let FormControl::Link { pick, feed } = control else {
            return;
        };
        if feed.generation != generation {
            return;
        }
        match result {
            Ok(options) => {
                let Options { options, .. } = options;
                feed.choices = options;
                let choices = feed.pick_choices();
                pick.update(cx, |pick, cx| {
                    pick.set_choices(choices, cx);
                    pick.set_loading(false, cx);
                });
            }
            Err(_) => {
                tracing::warn!(field = index, "the choices for a link could not be read");
                pick.update(cx, |pick, cx| pick.set_loading(false, cx));
            }
        }
    }

    /// The places the keyboard moves through with Tab, in order.
    fn tab_order(&self, cx: &App) -> Vec<FocusTarget> {
        let mut targets = Vec::new();
        for field in &self.fields {
            match &field.control {
                FormControl::Text { input, tab } => targets.push(FocusTarget {
                    anchor: tab.clone(),
                    target: input.focus_handle(cx),
                }),
                FormControl::LongText { input } => {
                    let handle = input.focus_handle(cx);
                    targets.push(FocusTarget {
                        anchor: handle.clone(),
                        target: handle,
                    });
                }
                FormControl::Number { input } => {
                    let handle = input.focus_handle(cx);
                    targets.push(FocusTarget {
                        anchor: handle.clone(),
                        target: handle,
                    });
                }
                FormControl::Date { picker } => {
                    let handle = picker.focus_handle(cx);
                    targets.push(FocusTarget {
                        anchor: handle.clone(),
                        target: handle,
                    });
                }
                FormControl::Moment {
                    picker,
                    time,
                    time_tab,
                } => {
                    let picker_handle = picker.focus_handle(cx);
                    targets.push(FocusTarget {
                        anchor: picker_handle.clone(),
                        target: picker_handle,
                    });
                    targets.push(FocusTarget {
                        anchor: time_tab.clone(),
                        target: time.focus_handle(cx),
                    });
                }
                FormControl::Flag { tick } => {
                    let handle = tick.focus_handle(cx);
                    targets.push(FocusTarget {
                        anchor: handle.clone(),
                        target: handle,
                    });
                }
                FormControl::Choice { pick } | FormControl::Link { pick, .. } => {
                    let handle = pick.focus_handle(cx);
                    targets.push(FocusTarget {
                        anchor: handle.clone(),
                        target: handle,
                    });
                }
            }
        }
        targets.push(FocusTarget {
            anchor: self.add_focus.clone(),
            target: self.add_focus.clone(),
        });
        targets.push(FocusTarget {
            anchor: self.cancel_focus.clone(),
            target: self.cancel_focus.clone(),
        });
        targets
    }

    /// Moves the keyboard to the next or the previous tab stop, wrapping round.
    fn move_focus(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.tab_order(cx);
        if targets.is_empty() {
            return;
        }
        let current = targets.iter().position(|place| {
            place.anchor.contains_focused(window, cx) || place.target.contains_focused(window, cx)
        });
        let next = match (current, backwards) {
            (Some(index), false) => (index + 1) % targets.len(),
            (Some(index), true) => (index + targets.len() - 1) % targets.len(),
            (None, false) => 0,
            (None, true) => targets.len() - 1,
        };
        let next = targets[next].target.clone();
        window.focus(&next, cx);
    }

    /// Tab moves to the next field or button.
    fn on_next_focus(&mut self, _: &FormNext, window: &mut Window, cx: &mut Context<Self>) {
        self.move_focus(false, window, cx);
        cx.stop_propagation();
    }

    /// Shift+Tab moves to the field or button before.
    fn on_prev_focus(&mut self, _: &FormPrev, window: &mut Window, cx: &mut Context<Self>) {
        self.move_focus(true, window, cx);
        cx.stop_propagation();
    }

    /// Enter or Space on a button takes it.
    fn on_activate(&mut self, _: &FormActivate, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        if self.add_focus.contains_focused(window, cx) {
            self.submit(window, cx);
        } else if self.cancel_focus.contains_focused(window, cx) {
            self.cancel(cx);
        }
    }

    /// Enter in an empty one-line field does what Add does.
    fn on_text_enter(
        &mut self,
        _: &blank_ui::text_input::Enter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.saving {
            self.submit(window, cx);
        }
    }

    /// Esc closes the form and keeps nothing.
    fn on_dismiss(&mut self, _: &Dismiss, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.saving {
            self.cancel(cx);
        }
        cx.stop_propagation();
    }

    /// Esc in a closed pick-list is passed up to the form, which closes.
    fn on_closed_pick_escape(
        &mut self,
        _: &blank_ui::pick_list::PickListEscape,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.saving {
            self.cancel(cx);
        }
        cx.stop_propagation();
    }

    /// Draws one field's control and the line under it when it still needs a value.
    fn field_stack(&self, field: &FormField, window: &Window, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let mut column = div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .gap(px(4.0))
            .child(control_element(field, window, cx, self.saving));
        if field.missing {
            column = column.child(
                div()
                    .text_meta()
                    .text_color(colors.bad)
                    .child("This needs a value."),
            );
        }
        column
    }

    /// Draws a layout field's label above its control in the small quiet text.
    fn label_stack(&self, field: &FormField, window: &Window, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let mut label = div().flex().items_center().gap(px(4.0)).min_w_0().child(
            div()
                .min_w_0()
                .truncate()
                .text_meta()
                .text_color(colors.soft)
                .child(field.label.clone()),
        );
        if field.spec.required {
            label = label.child(
                div()
                    .flex_none()
                    .text_meta()
                    .text_color(colors.soft)
                    .child("Needed"),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .w_full()
            .min_w_0()
            .child(label)
            .child(self.field_stack(field, window, cx))
    }

    /// Draws the form in the AI's rows, with fields it left out after them evenly.
    fn layout_body(&self, buttons: Div, window: &Window, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let rows = self.layout.as_ref().map(|layout| layout.rows.as_slice());
        let mut placed = vec![false; self.fields.len()];
        let mut body = div().flex().flex_col().gap(px(FORM_GAP)).w_full();
        for row in rows.unwrap_or_default() {
            let mut line = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_start()
                .gap(px(FORM_GAP))
                .w_full();
            let mut any = false;
            for item in row {
                let Some(index) = (0..self.fields.len())
                    .find(|&index| !placed[index] && self.fields[index].key == item.column)
                else {
                    continue;
                };
                placed[index] = true;
                any = true;
                line = line.child(layout_cell(item).child(self.label_stack(
                    &self.fields[index],
                    window,
                    cx,
                )));
            }
            if any {
                body = body.child(line);
            }
        }
        let extras: Vec<usize> = (0..self.fields.len())
            .filter(|&index| !placed[index])
            .collect();
        if !extras.is_empty() {
            let mut line = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_start()
                .gap(px(FORM_GAP))
                .w_full();
            for index in extras {
                line = line.child(
                    div()
                        .flex_grow(1.0)
                        .flex_shrink(1.0)
                        .flex_basis(relative(0.0))
                        .min_w(px(field_least(self.fields[index].spec.kind).max(120.0)))
                        .child(self.label_stack(&self.fields[index], window, cx)),
                );
            }
            body = body.child(line);
        }
        if let Some(refusal) = &self.refusal {
            body = body.child(
                div()
                    .text_meta()
                    .text_color(colors.bad)
                    .child(refusal.clone()),
            );
        }
        body.child(div().flex().justify_end().w_full().child(buttons))
    }

    /// Draws one field's label and control, for a form without columns.
    fn render_field(&self, field: &FormField, window: &Window, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let label = div()
            .flex_none()
            .w(px(104.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(field.label.clone()),
            )
            .when(field.spec.required, |this| {
                this.child(
                    div()
                        .flex_none()
                        .text_meta()
                        .text_color(colors.soft)
                        .child("Needed"),
                )
            });
        let mut column = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(4.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .child(label)
                    .child(div().flex_1().min_w_0().child(control_element(
                        field,
                        window,
                        cx,
                        self.saving,
                    ))),
            );
        if field.missing {
            column = column.child(
                div()
                    .pl(px(118.0))
                    .text_meta()
                    .text_color(colors.bad)
                    .child("This needs a value."),
            );
        }
        column
    }

    /// Puts the keyboard on the Add button, for the picture tool.
    pub fn focus_add_for_scene(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_target = None;
        window.focus(&self.add_focus, cx);
    }
}

/// Gives a field in the AI's layout row the room the layout gave it.
fn layout_cell(item: &PlannedField) -> Div {
    let cell = div().min_w_0();
    if let Some(width) = item.width {
        cell.flex_grow(0.0).flex_shrink(1.0).flex_basis(px(width))
    } else {
        cell.flex_grow(item.grow.unwrap_or(1.0))
            .flex_shrink(1.0)
            .flex_basis(relative(0.0))
    }
}

/// Sizes a form cell to stand under a column of its list.
fn slot_cell(room: ColumnRoom, least: f32) -> Div {
    let cell = div().min_w(px(least));
    match room {
        ColumnRoom::Fixed(chars) => cell
            .flex_grow(0.0)
            .flex_shrink(1.0)
            .flex_basis(px(chars as f32 * 8.0 + 8.0)),
        ColumnRoom::Pixels(width) => cell.flex_grow(0.0).flex_shrink(1.0).flex_basis(px(width)),
        ColumnRoom::Share(share) => cell
            .flex_grow(share)
            .flex_shrink(1.0)
            .flex_basis(relative(0.0)),
    }
}

/// Draws the box a one-line field sits in, the quiet control height.
fn text_box(cx: &App, focused: bool, disabled: bool, missing: bool) -> Div {
    let colors = cx.theme().colors;
    let border = if missing {
        colors.bad
    } else if focused {
        colors.focus
    } else {
        colors.edge
    };
    let mut field = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .h(px(sizes::CONTROL_HEIGHT))
        .px(px(9.0))
        .rounded(px(sizes::CORNER_CONTROL))
        .border_1()
        .border_color(border)
        .bg(colors.field)
        .overflow_hidden()
        .text_body()
        .text_color(if disabled { colors.off } else { colors.ink });
    if focused && !missing {
        field = field.shadow(vec![
            gpui::BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
        ]);
    }
    field
}

/// Draws a bad line around a control that still needs a value.
fn marked(wrapper: Div, missing: bool, colors: blank_theme::ThemeColors) -> Div {
    if missing {
        wrapper.relative().child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .rounded(px(sizes::CORNER_CONTROL))
                .border_1()
                .border_color(colors.bad),
        )
    } else {
        wrapper
    }
}

/// Draws the control a field's kind uses, in the compact size.
fn control_element(field: &FormField, window: &Window, cx: &App, disabled: bool) -> AnyElement {
    let colors = cx.theme().colors;
    let missing = field.missing;
    match &field.control {
        FormControl::Text { input, tab } => {
            if disabled {
                return div()
                    .w_full()
                    .child(
                        text_box(cx, false, true, missing).child(input.read(cx).text().to_string()),
                    )
                    .into_any_element();
            }
            let focused = input.focus_handle(cx).is_focused(window);
            div()
                .w_full()
                .track_focus(tab)
                .child(text_box(cx, focused, false, missing).child(input.clone()))
                .into_any_element()
        }
        FormControl::LongText { input } => {
            marked(div().w_full().child(input.clone()), missing, colors).into_any_element()
        }
        FormControl::Number { input } => {
            marked(div().w_full().child(input.clone()), missing, colors).into_any_element()
        }
        FormControl::Date { picker } => {
            marked(div().w_full().child(picker.clone()), missing, colors).into_any_element()
        }
        FormControl::Moment {
            picker,
            time,
            time_tab,
        } => {
            let time_field = if disabled {
                div()
                    .w(px(96.0))
                    .child(text_box(cx, false, true, false).child(time.read(cx).text().to_string()))
            } else {
                let focused = time.focus_handle(cx).is_focused(window);
                div()
                    .w(px(96.0))
                    .track_focus(time_tab)
                    .child(text_box(cx, focused, false, false).child(time.clone()))
            };
            let pair = div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(marked(
                    div().flex_1().min_w_0().child(picker.clone()),
                    missing,
                    colors,
                ))
                .child(time_field);
            pair.into_any_element()
        }
        FormControl::Flag { tick } => div()
            .flex()
            .items_center()
            .h(px(sizes::CONTROL_HEIGHT))
            .child(tick.clone())
            .into_any_element(),
        FormControl::Choice { pick } | FormControl::Link { pick, .. } => {
            marked(div().w_full().child(pick.clone()), missing, colors).into_any_element()
        }
    }
}

/// What a field starts with, when it can hold `value`.
fn starting_snapshot(spec: &FieldSpec, value: &str) -> Option<FieldSnapshot> {
    if value.is_empty() {
        return None;
    }
    match spec.kind {
        FieldKind::Text | FieldKind::Email | FieldKind::Phone | FieldKind::Web => {
            Some(FieldSnapshot::Text(value.to_string()))
        }
        FieldKind::LongText => Some(FieldSnapshot::LongText(value.to_string())),
        FieldKind::Number | FieldKind::Money | FieldKind::Percent => {
            Some(FieldSnapshot::Number(value.to_string()))
        }
        FieldKind::Date => Some(FieldSnapshot::Date(Some(value.to_string()))),
        FieldKind::Moment => {
            let (day, time) = value.split_once(' ').unwrap_or((value, ""));
            Some(FieldSnapshot::Moment {
                day: Some(day.to_string()),
                time: time.to_string(),
            })
        }
        FieldKind::Flag => match value {
            "true" => Some(FieldSnapshot::Flag(true)),
            "false" => Some(FieldSnapshot::Flag(false)),
            _ => None,
        },
        FieldKind::Choice => spec
            .choices
            .iter()
            .any(|choice| choice == value)
            .then(|| FieldSnapshot::Choice(Some(value.to_string()))),
        FieldKind::Link | FieldKind::File => None,
    }
}

/// Whether a field holds a value right now.
fn field_has_value(field: &FormField, cx: &App) -> bool {
    match &field.control {
        FormControl::Text { input, .. } => !input.read(cx).text().is_empty(),
        FormControl::LongText { input } => !input.read(cx).text().is_empty(),
        FormControl::Number { input } => input.read(cx).value().is_some(),
        FormControl::Date { picker } => picker.read(cx).day().is_some(),
        FormControl::Moment { picker, .. } => picker.read(cx).day().is_some(),
        FormControl::Flag { tick } => tick.read(cx).is_ticked(),
        FormControl::Choice { pick } => pick.read(cx).chosen().is_some(),
        FormControl::Link { feed, .. } => feed.chosen.is_some(),
    }
}

/// What a control holds right now, so it can be made again with the same value.
fn snapshot_control(control: &FormControl, cx: &App) -> FieldSnapshot {
    match control {
        FormControl::Text { input, .. } => FieldSnapshot::Text(input.read(cx).text().to_string()),
        FormControl::LongText { input } => {
            FieldSnapshot::LongText(input.read(cx).text().to_string())
        }
        FormControl::Number { input } => FieldSnapshot::Number(input.read(cx).text().to_string()),
        FormControl::Date { picker } => FieldSnapshot::Date(picker.read(cx).day()),
        FormControl::Moment { picker, time, .. } => FieldSnapshot::Moment {
            day: picker.read(cx).day(),
            time: time.read(cx).text().to_string(),
        },
        FormControl::Flag { tick } => FieldSnapshot::Flag(tick.read(cx).is_ticked()),
        FormControl::Choice { pick } => {
            FieldSnapshot::Choice(pick.read(cx).chosen().map(str::to_string))
        }
        FormControl::Link { pick, feed } => FieldSnapshot::Link {
            chosen: feed.chosen.clone(),
            chosen_text: pick.read(cx).chosen().map(str::to_string),
            choices: feed.choices.clone(),
        },
    }
}

/// Gives a newly made control the value it held before.
fn apply_snapshot(
    control: &mut FormControl,
    snapshot: FieldSnapshot,
    cx: &mut Context<NewRowForm>,
) {
    match (control, snapshot) {
        (FormControl::Text { input, .. }, FieldSnapshot::Text(text)) => {
            input.update(cx, |input, cx| input.set_text(text, cx));
        }
        (FormControl::LongText { input }, FieldSnapshot::LongText(text)) => {
            input.update(cx, |input, cx| input.set_text(text, cx));
        }
        (FormControl::Number { input }, FieldSnapshot::Number(text)) => {
            input.update(cx, |input, cx| {
                input.set_value((!text.is_empty()).then_some(text.as_str()), cx)
            });
        }
        (FormControl::Date { picker }, FieldSnapshot::Date(day)) => {
            picker.update(cx, |picker, cx| picker.set_day(day.as_deref(), cx));
        }
        (
            FormControl::Moment { picker, time, .. },
            FieldSnapshot::Moment {
                day,
                time: time_text,
            },
        ) => {
            picker.update(cx, |picker, cx| picker.set_day(day.as_deref(), cx));
            time.update(cx, |time, cx| time.set_text(time_text, cx));
        }
        (FormControl::Flag { tick }, FieldSnapshot::Flag(ticked)) => {
            tick.update(cx, |tick, cx| tick.set_ticked(ticked, cx));
        }
        (FormControl::Choice { pick }, FieldSnapshot::Choice(chosen)) => {
            pick.update(cx, |pick, cx| {
                pick.set_chosen(chosen.map(SharedString::from), cx)
            });
        }
        (
            FormControl::Link { pick, feed },
            FieldSnapshot::Link {
                chosen,
                chosen_text,
                choices,
            },
        ) => {
            feed.chosen = chosen;
            feed.chosen_text = chosen_text.clone();
            feed.choices = choices;
            let pick_choices = feed.pick_choices();
            pick.update(cx, |pick, cx| {
                pick.set_choices(pick_choices, cx);
                pick.set_chosen(chosen_text.map(SharedString::from), cx);
            });
        }
        _ => {}
    }
}

/// Reads the value a field holds as JSON, or `None` when it is empty.
fn field_value(field: &FormField, cx: &App) -> Option<Json> {
    match &field.control {
        FormControl::Text { input, .. } => {
            let text = input.read(cx).text().to_string();
            (!text.is_empty()).then_some(Json::String(text))
        }
        FormControl::LongText { input } => {
            let text = input.read(cx).text().to_string();
            (!text.is_empty()).then_some(Json::String(text))
        }
        FormControl::Number { input } => {
            let text = input.read(cx).value()?;
            Some(parse_json(&text).unwrap_or(Json::String(text)))
        }
        FormControl::Date { picker } => picker.read(cx).day().map(Json::String),
        FormControl::Moment { picker, time, .. } => {
            let day = picker.read(cx).day()?;
            let time = time.read(cx).text().trim().to_string();
            let value = if time.is_empty() {
                day
            } else {
                format!("{day}T{time}")
            };
            Some(Json::String(value))
        }
        FormControl::Flag { tick } => Some(Json::Bool(tick.read(cx).is_ticked())),
        FormControl::Choice { pick } => pick
            .read(cx)
            .chosen()
            .map(|chosen| Json::String(chosen.to_string())),
        FormControl::Link { feed, .. } => feed.chosen.clone(),
    }
}

/// Builds one field's control and its event subscriptions.
#[allow(clippy::too_many_arguments)]
fn make_control(
    index: usize,
    spec: &FieldSpec,
    today: &str,
    disabled: bool,
    snapshot: Option<FieldSnapshot>,
    lines: Option<u32>,
    window: &mut Window,
    cx: &mut Context<NewRowForm>,
) -> (FormControl, Vec<Subscription>, Vec<Subscription>) {
    let mut focus_links = Vec::new();
    let label = spec.column.as_str();
    let mut control = match spec.kind {
        // File fields are left out of the new-row form before controls are made.
        FieldKind::File
        | FieldKind::Text
        | FieldKind::Email
        | FieldKind::Phone
        | FieldKind::Web => {
            let input = cx.new(|cx| TextInput::new(window, cx).with_placeholder(label));
            let tab = cx.focus_handle().tab_stop(!disabled);
            let focus_input = input.clone();
            focus_links.push(cx.on_focus(&tab, window, move |_this, window, cx| {
                focus_input.focus_handle(cx).focus(window, cx);
            }));
            FormControl::Text { input, tab }
        }
        FieldKind::LongText => {
            let max_lines = lines.map(|lines| lines as usize).unwrap_or(4);
            let input = cx.new(|cx| {
                LongTextInput::new(window, cx)
                    .with_placeholder(label)
                    .with_max_lines(max_lines)
                    .disabled(disabled)
            });
            FormControl::LongText { input }
        }
        FieldKind::Number | FieldKind::Money | FieldKind::Percent => {
            let kind = spec.kind;
            let input = cx.new(|cx| {
                let mut builder = NumberField::new(window, cx)
                    .with_size(FieldSize::Compact)
                    .disabled(disabled);
                if kind == FieldKind::Money {
                    builder = builder.money("");
                } else if kind == FieldKind::Percent {
                    builder = builder.with_suffix("%");
                }
                builder.with_placeholder(label)
            });
            FormControl::Number { input }
        }
        FieldKind::Date => {
            let picker = cx.new(|cx| {
                DatePicker::new(window, cx)
                    .with_size(FieldSize::Compact)
                    .with_today(today)
                    .with_empty_label(label)
                    .disabled(disabled)
            });
            FormControl::Date { picker }
        }
        FieldKind::Moment => {
            let picker = cx.new(|cx| {
                DatePicker::new(window, cx)
                    .with_size(FieldSize::Compact)
                    .with_today(today)
                    .with_empty_label(label)
                    .disabled(disabled)
            });
            let time = cx.new(|cx| TextInput::new(window, cx).with_placeholder("14:30"));
            let time_tab = cx.focus_handle().tab_stop(!disabled);
            let focus_time = time.clone();
            focus_links.push(cx.on_focus(&time_tab, window, move |_this, window, cx| {
                focus_time.focus_handle(cx).focus(window, cx);
            }));
            FormControl::Moment {
                picker,
                time,
                time_tab,
            }
        }
        FieldKind::Flag => {
            let tick = cx.new(|cx| TickBox::new(cx).with_disabled(disabled));
            FormControl::Flag { tick }
        }
        FieldKind::Choice => {
            let choices: Vec<PickChoice> = spec
                .choices
                .iter()
                .map(|choice| PickChoice::new(choice.clone(), choice.clone()))
                .collect();
            let required = spec.required;
            let pick = cx.new(|cx| {
                let pick = PickList::new(window, cx)
                    .compact()
                    .with_placeholder(label)
                    .with_choices(choices)
                    .with_disabled(disabled);
                if required { pick.with_no_none() } else { pick }
            });
            FormControl::Choice { pick }
        }
        FieldKind::Link => {
            let required = spec.required;
            let pick = cx.new(|cx| {
                let pick = PickList::new(window, cx)
                    .compact()
                    .with_placeholder(label)
                    .with_search(true)
                    .with_disabled(disabled);
                if required { pick.with_no_none() } else { pick }
            });
            FormControl::Link {
                pick,
                feed: LinkFeed::default(),
            }
        }
    };
    if let Some(snapshot) = snapshot {
        apply_snapshot(&mut control, snapshot, cx);
    }
    let subscriptions = subscribe_control(&control, index, window, cx);
    (control, subscriptions, focus_links)
}

/// Subscribes to a control's events once its starting value is in place.
fn subscribe_control(
    control: &FormControl,
    index: usize,
    window: &mut Window,
    cx: &mut Context<NewRowForm>,
) -> Vec<Subscription> {
    let mut subscriptions = Vec::new();
    match control {
        FormControl::Text { input, .. } => {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this: &mut NewRowForm, _, event: &TextInputEvent, window, cx| match event {
                    TextInputEvent::Changed => this.value_changed(index, cx),
                    TextInputEvent::Submitted(_) => this.submit(window, cx),
                },
            ));
        }
        FormControl::LongText { input } => {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this: &mut NewRowForm, _, event: &LongTextInputEvent, window, cx| match event
                {
                    LongTextInputEvent::Changed => this.value_changed(index, cx),
                    LongTextInputEvent::Submitted(_) => this.submit(window, cx),
                    LongTextInputEvent::Cancelled => this.cancel(cx),
                },
            ));
        }
        FormControl::Number { input } => {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this: &mut NewRowForm, _, event: &NumberFieldEvent, window, cx| match event {
                    NumberFieldEvent::Changed => this.value_changed(index, cx),
                    NumberFieldEvent::Submitted(_) => this.submit(window, cx),
                    NumberFieldEvent::Cancelled => this.cancel(cx),
                },
            ));
        }
        FormControl::Date { picker } => {
            subscriptions.push(cx.subscribe_in(
                picker,
                window,
                move |this: &mut NewRowForm, _, event: &DatePickerEvent, _window, cx| match event {
                    DatePickerEvent::Picked(_) | DatePickerEvent::Cleared => {
                        this.value_changed(index, cx)
                    }
                    DatePickerEvent::Closed => {}
                },
            ));
        }
        FormControl::Moment { picker, time, .. } => {
            subscriptions.push(cx.subscribe_in(
                picker,
                window,
                move |this: &mut NewRowForm, _, event: &DatePickerEvent, _window, cx| match event {
                    DatePickerEvent::Picked(_) | DatePickerEvent::Cleared => {
                        this.value_changed(index, cx)
                    }
                    DatePickerEvent::Closed => {}
                },
            ));
            subscriptions.push(cx.subscribe_in(
                time,
                window,
                move |this: &mut NewRowForm, _, event: &TextInputEvent, window, cx| match event {
                    TextInputEvent::Changed => this.value_changed(index, cx),
                    TextInputEvent::Submitted(_) => this.submit(window, cx),
                },
            ));
        }
        FormControl::Flag { tick } => {
            subscriptions.push(cx.subscribe_in(
                tick,
                window,
                move |this: &mut NewRowForm, _, _: &TickBoxEvent, _window, cx| {
                    this.value_changed(index, cx);
                },
            ));
        }
        FormControl::Choice { pick } => {
            subscriptions.push(cx.subscribe_in(
                pick,
                window,
                move |this: &mut NewRowForm, _, event: &PickListEvent, _window, cx| {
                    if let PickListEvent::Picked(_) = event {
                        this.value_changed(index, cx);
                    }
                },
            ));
        }
        FormControl::Link { pick, .. } => {
            subscriptions.push(cx.subscribe_in(
                pick,
                window,
                move |this: &mut NewRowForm, _, event: &PickListEvent, _window, cx| {
                    this.link_event(index, event, cx);
                },
            ));
            let observed = pick.clone();
            subscriptions.push(cx.observe(pick, move |this: &mut NewRowForm, _, cx| {
                let open = observed.read(cx).is_open();
                this.link_pick_changed(index, open, cx);
            }));
        }
    }
    subscriptions
}

impl Render for NewRowForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        if self.controls_disabled != self.saving {
            let disabled = self.saving;
            self.rebuild_controls(disabled, window, cx);
            self.controls_disabled = disabled;
        }
        if let Some(index) = self.focus_target.take()
            && let Some(target) = self.tab_order(cx).get(index)
        {
            let target = target.target.clone();
            window.focus(&target, cx);
        }

        let count = self.fields.len();
        let buttons = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .id("list-form-cancel-focus")
                    .track_focus(&self.cancel_focus)
                    .key_context("ListFormButton")
                    .child(
                        Button::new("list-form-cancel", "Cancel")
                            .quiet()
                            .disabled(self.saving)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                    ),
            )
            .child(
                div()
                    .id("list-form-add-focus")
                    .track_focus(&self.add_focus)
                    .key_context("ListFormButton")
                    .child(
                        Button::new("list-form-add", if self.saving { "Adding" } else { "Add" })
                            .disabled(self.saving)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            );

        let mut body = div().flex().flex_col().gap(px(8.0));
        let slots = self.slots_with_room();
        let laid_out = self.layout.is_some() || (self.slots.is_some() && slots.is_none());
        if laid_out {
            body = self.layout_body(buttons, window, cx);
        } else if let Some(slots) = slots {
            let mut used = vec![false; count];
            let mut lead = div().flex().flex_row().items_start().gap(px(COLUMN_GAP));
            for slot in slots {
                let cell = slot_cell(slot.room, self.slot_least(slot));
                if let Some(index) = slot.field
                    && let Some(field) = self.fields.get(index)
                {
                    if let Some(used) = used.get_mut(index) {
                        *used = true;
                    }
                    lead = lead.child(cell.child(self.field_stack(field, window, cx)));
                } else {
                    lead = lead.child(cell);
                }
            }
            body = body.child(lead);
            if let Some(refusal) = &self.refusal {
                body = body.child(
                    div()
                        .text_meta()
                        .text_color(colors.bad)
                        .child(refusal.clone()),
                );
            }
            let mut extras = div()
                .flex()
                .flex_row()
                .items_start()
                .flex_1()
                .min_w_0()
                .gap(px(COLUMN_GAP));
            for (index, field) in self.fields.iter().enumerate() {
                if used.get(index).copied().unwrap_or(false) {
                    continue;
                }
                extras = extras.child(
                    div()
                        .flex_1()
                        .min_w(px(60.0))
                        .max_w(px(160.0))
                        .child(self.field_stack(field, window, cx)),
                );
            }
            let tail = div()
                .flex()
                .flex_row()
                .items_start()
                .w_full()
                .gap(px(COLUMN_GAP))
                .child(extras)
                .child(div().flex_none().child(buttons));
            body = body.child(tail);
        } else {
            let mut fields = div().flex().flex_col();
            for line_index in 0..count.div_ceil(2) {
                let mut line = div().flex().gap(px(48.0));
                let mut in_line = 0;
                for offset in 0..2 {
                    let index = line_index * 2 + offset;
                    if let Some(field) = self.fields.get(index) {
                        line = line.child(self.render_field(field, window, cx));
                        in_line += 1;
                    }
                }
                if in_line == 1 {
                    line = line.child(div().flex_1().min_w_0());
                }
                fields = fields.child(line);
            }
            body = body.child(fields);
            if let Some(refusal) = &self.refusal {
                body = body.child(
                    div()
                        .mt(px(8.0))
                        .text_meta()
                        .text_color(colors.bad)
                        .child(refusal.clone()),
                );
            }
            body = body.child(div().mt(px(12.0)).flex().justify_end().child(buttons));
        }

        let root = div()
            .id("list-new-row-form")
            .flex_none()
            .flex()
            .flex_col()
            .py(px(10.0))
            .px(px(15.0))
            .rounded(px(sizes::CORNER_CONTAINER))
            .border_1()
            .border_color(colors.edge)
            .bg(colors.band)
            .text_body()
            .text_color(colors.ink)
            .key_context("ListForm")
            .on_action(cx.listener(Self::on_next_focus))
            .on_action(cx.listener(Self::on_prev_focus))
            .on_action(cx.listener(Self::on_activate))
            .on_action(cx.listener(Self::on_text_enter))
            .on_action(cx.listener(Self::on_dismiss))
            .on_action(cx.listener(Self::on_closed_pick_escape))
            .child(body);
        if laid_out { root.w_full() } else { root }
    }
}
