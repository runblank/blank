//! A sheet's actions: its buttons and the form that asks before one runs.

use std::cell::Cell;

use blank_core::{ActionButton, AskField, FieldKind, FieldSpec, Json, JsonMap, Origin, parse_json};
use blank_protocol::Changed;
use blank_theme::ActiveTheme;
use blank_ui::sizes::{CONTROL_HEIGHT, CORNER_CONTAINER, CORNER_CONTROL};
use blank_ui::{
    Button, DatePicker, DatePickerEvent, FieldSize, LongTextInput, LongTextInputEvent, NumberField,
    NumberFieldEvent, PickChoice, PickList, PickListEvent, RowMenu, RowMenuEvent, RowMenuItem,
    TextInput, TextInputEvent, TextStyles, TickBox, TickBoxEvent, ToastTone, icons,
};
use gpui::{
    AnyElement, App, BoxShadow, Context, Div, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, Render, SharedString, Subscription, Window, div, prelude::*, px, svg,
};

use crate::actions::{Dismiss, FormActivate, FormNext, FormPrev};
use crate::sheet::{SheetEvent, SheetView};
use crate::sheet_edit::{normalize_time, today_utc};

/// How many actions a sheet shows as buttons before the rest go under a menu.
const MOST_BUTTONS: usize = 3;

/// One action form open on a sheet.
pub(crate) struct OpenActionForm {
    /// The name of the action it asks for.
    pub(crate) act: String,
    /// The form itself.
    pub(crate) form: Entity<ActionForm>,
    /// Keeps the form's events coming.
    _events: Subscription,
}

/// The actions a sheet offers and what is open for them.
pub struct SheetActions {
    /// The actions the sheet offered when it was last read.
    offered: Vec<ActionButton>,
    /// The tab stops of the buttons shown in the header row.
    handles: Vec<FocusHandle>,
    /// Whether an action is running right now.
    running: bool,
    /// Which of the actions shown as buttons is running right now.
    running_index: Option<usize>,
    /// The open action form, if one is open.
    form: Option<OpenActionForm>,
    /// Why an action was refused, when no form is open to show it in.
    refusal: Option<String>,
    /// The actions beyond the first three, which stand under the menu.
    menu_actions: Vec<ActionButton>,
    /// The menu that holds the actions beyond the first three.
    menu: Option<Entity<RowMenu>>,
    /// Keeps the menu's events coming.
    _menu_events: Option<Subscription>,
    /// An action the menu took, for the next draw to start.
    pending_menu: Cell<Option<usize>>,
}

impl Default for SheetActions {
    fn default() -> Self {
        Self::new()
    }
}

impl SheetActions {
    /// A sheet with no actions shown yet.
    pub fn new() -> Self {
        Self {
            offered: Vec::new(),
            handles: Vec::new(),
            running: false,
            running_index: None,
            form: None,
            refusal: None,
            menu_actions: Vec::new(),
            menu: None,
            _menu_events: None,
            pending_menu: Cell::new(None),
        }
    }

    /// Takes what the sheet offers now, closing a form whose action is gone.
    pub fn sync(&mut self, actions: &[ActionButton], cx: &mut Context<SheetView>) {
        if let Some(open) = &self.form
            && !actions.iter().any(|action| action.act == open.act)
        {
            self.form = None;
        }
        let wanted = actions.len().min(MOST_BUTTONS);
        while self.handles.len() < wanted {
            self.handles.push(cx.focus_handle().tab_stop(true));
        }
        self.handles.truncate(wanted);
        self.offered = actions.to_vec();
        let rest: Vec<ActionButton> = self.offered.iter().skip(MOST_BUTTONS).cloned().collect();
        let same = self.menu_actions.len() == rest.len()
            && self.menu_actions.iter().zip(&rest).all(|(old, new)| {
                old.label == new.label
                    && old.act == new.act
                    && old.email == new.email
                    && old.whatsapp == new.whatsapp
            });
        if !same {
            self.menu = None;
            self._menu_events = None;
            self.menu_actions = rest;
            if !self.menu_actions.is_empty() {
                let items: Vec<RowMenuItem> = self
                    .menu_actions
                    .iter()
                    .map(|action| RowMenuItem::new(action.label.clone()))
                    .collect();
                let menu = cx.new(|cx| RowMenu::new(items, cx));
                let events = cx.subscribe(
                    &menu,
                    |this: &mut SheetView, _, event: &RowMenuEvent, cx| {
                        let RowMenuEvent::Taken(local) = event;
                        this.actions.pending_menu.set(Some(MOST_BUTTONS + *local));
                        cx.notify();
                    },
                );
                self.menu = Some(menu);
                self._menu_events = Some(events);
            }
        }
    }

    /// The open action form, when one is open.
    pub(crate) fn open_form(&self) -> Option<Entity<ActionForm>> {
        self.form.as_ref().map(|open| open.form.clone())
    }

    /// Whether an action is running right now.
    pub(crate) fn is_running(&self) -> bool {
        self.running
    }

    /// The row of action buttons under the sheet's title, and why one was refused.
    pub fn render_row(&self, window: &mut Window, cx: &mut Context<SheetView>) -> AnyElement {
        if let Some(index) = self.pending_menu.take() {
            let view = cx.entity();
            window.defer(cx, move |window, cx| {
                view.update(cx, |this, cx| this.click_action(index, window, cx));
            });
        }
        let colors = cx.theme().colors;
        let single = self.offered.len() == 1;
        let mut row = div().flex().items_center().gap(px(8.0));
        for (index, action) in self.offered.iter().take(MOST_BUTTONS).enumerate() {
            let label: SharedString = action.label.clone().into();
            let writes = match (&action.email, &action.whatsapp) {
                (Some(_), _) => Some(icons::MAIL),
                (None, Some(_)) => Some(icons::MESSAGE_CIRCLE),
                (None, None) => None,
            };
            let primary = index == 0 && single && writes.is_none();
            let mut button = if primary {
                Button::new(("sheet-action", index), label)
            } else {
                Button::new(("sheet-action", index), label).plain()
            };
            if let Some(icon) = writes {
                button = button.icon(icon);
            }
            if self.running {
                if self.running_index == Some(index) {
                    button = button.working(true);
                } else {
                    button = button.disabled(true);
                }
            }
            let mut slot = div()
                .id(("sheet-action-slot", index))
                .flex()
                .items_center()
                .min_w_0()
                .max_w(px(200.0))
                .truncate();
            if !self.running
                && let Some(handle) = self.handles.get(index)
            {
                slot =
                    slot.track_focus(handle)
                        .key_context("SheetAction")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.click_action(index, window, cx)
                        }))
                        .on_action(cx.listener(move |this, _: &FormActivate, window, cx| {
                            this.click_action(index, window, cx)
                        }));
            }
            row = row.child(slot.child(button));
        }
        if !self.menu_actions.is_empty() {
            if self.running {
                row = row.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(24.0))
                        .rounded(px(6.0))
                        .child(
                            svg()
                                .data(icons::ELLIPSIS)
                                .flex_none()
                                .size(px(16.0))
                                .text_color(colors.off),
                        ),
                );
            } else if let Some(menu) = &self.menu {
                row = row.child(menu.clone());
            }
        }
        if self.running && self.running_index.is_none_or(|index| index >= MOST_BUTTONS) {
            row = row.child(div().text_meta().text_color(colors.soft).child("Working"));
        }
        let mut column = div().flex().flex_col().items_start().child(row);
        if let Some(refusal) = &self.refusal {
            column = column.child(
                div()
                    .mt(px(8.0))
                    .max_w(px(560.0))
                    .text_meta()
                    .text_color(colors.bad)
                    .child(refusal.clone()),
            );
        }
        column.into_any_element()
    }
}

/// What an action form tells the sheet.
pub enum ActionFormEvent {
    /// The filled button was pressed and the form built its input.
    Submitted { input: Json },
    /// The form was closed without running the action.
    Closed,
}

/// One control of an action form.
enum ActionControl {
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
}

/// What a control held, so it can be made again switched off or on.
enum ActionSnapshot {
    Text(String),
    LongText(String),
    Number(String),
    Date(Option<String>),
    Moment { day: Option<String>, time: String },
    Flag(bool),
    Choice(Option<String>),
}

/// One field of an action form.
struct ActionField {
    /// What the person reads above the control.
    label: String,
    /// The name the answer goes by and the kind of value it holds.
    spec: FieldSpec,
    /// The control a person uses.
    control: ActionControl,
    /// Whether a needed value was left empty when the action was asked.
    missing: bool,
}

/// A place the keyboard can stand in an action form.
struct ActionFocusTarget {
    /// The handle to look at to see whether the keyboard is in this place.
    anchor: FocusHandle,
    /// The handle to give the keyboard to.
    target: FocusHandle,
}

/// The short form an action asks for before it runs, opened in place on a sheet.
pub struct ActionForm {
    /// The filled button's words: the action's own label.
    label: SharedString,
    /// The fields, in the order the action asks for them.
    fields: Vec<ActionField>,
    /// Why the action was refused, shown above the buttons.
    refusal: Option<String>,
    /// The tab stop of the filled button.
    submit_focus: FocusHandle,
    /// The tab stop of the text button.
    cancel_focus: FocusHandle,
    /// Which focus target takes the keyboard on the next draw.
    focus_target: Option<usize>,
    /// Whether the action is running right now.
    running: bool,
    /// Whether the controls were last made switched off.
    controls_disabled: bool,
    /// How many value changes made by the picture tool are still to be left out.
    ignore_changes: usize,
    /// Field event subscriptions.
    _subscriptions: Vec<Subscription>,
    /// Wrapper focus subscriptions for text fields.
    _focus_links: Vec<Subscription>,
}

impl EventEmitter<ActionFormEvent> for ActionForm {}

impl ActionForm {
    /// Builds a form for one action, with the fields its ask entries name.
    pub fn new(
        window: &mut Window,
        label: impl Into<SharedString>,
        ask: Vec<AskField>,
        cx: &mut Context<Self>,
    ) -> Self {
        let today = today_utc();
        let ask: Vec<AskField> = ask
            .into_iter()
            .filter(|entry| entry.kind != FieldKind::File)
            .collect();
        let mut form = Self {
            label: label.into(),
            fields: Vec::with_capacity(ask.len()),
            refusal: None,
            submit_focus: cx.focus_handle().tab_stop(true),
            cancel_focus: cx.focus_handle().tab_stop(true),
            focus_target: Some(0),
            running: false,
            controls_disabled: false,
            ignore_changes: 0,
            _subscriptions: Vec::new(),
            _focus_links: Vec::new(),
        };
        for (index, entry) in ask.into_iter().enumerate() {
            let spec = FieldSpec {
                column: entry.name,
                kind: entry.kind,
                required: entry.required,
                choices: entry.choices,
            };
            let (control, mut subscriptions, mut focus_links) =
                make_action_control(index, &spec, &today, false, None, window, cx);
            form._subscriptions.append(&mut subscriptions);
            form._focus_links.append(&mut focus_links);
            form.fields.push(ActionField {
                label: entry.label,
                spec,
                control,
                missing: false,
            });
        }
        form
    }

    /// Switches the form off while the action runs, or back on when it refuses.
    pub fn set_running(&mut self, running: bool, cx: &mut Context<Self>) {
        self.running = running;
        cx.notify();
    }

    /// Says why the action was refused, above the buttons.
    pub fn show_refusal(&mut self, words: String, cx: &mut Context<Self>) {
        self.refusal = Some(words);
        cx.notify();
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
            ActionControl::Text { input, .. } => {
                if input.read(cx).text() != value {
                    ignore += 1;
                }
                input.update(cx, |input, cx| input.set_text(value, cx));
            }
            ActionControl::LongText { input } => {
                if input.read(cx).text() != value {
                    ignore += 1;
                }
                input.update(cx, |input, cx| input.set_text(value, cx));
            }
            ActionControl::Number { input } => {
                if input.read(cx).text() != value {
                    ignore += 1;
                }
                input.update(cx, |input, cx| {
                    input.set_value((!value.is_empty()).then_some(value), cx)
                });
            }
            ActionControl::Date { picker } => {
                picker.update(cx, |picker, cx| {
                    picker.set_day((!value.is_empty()).then_some(value), cx)
                });
            }
            ActionControl::Moment { picker, .. } => {
                picker.update(cx, |picker, cx| {
                    picker.set_day((!value.is_empty()).then_some(value), cx)
                });
            }
            ActionControl::Flag { tick } => {
                tick.update(cx, |tick, cx| tick.set_ticked(value == "true", cx));
            }
            ActionControl::Choice { pick } => {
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

    /// Marks the field that writes `column` as needing a value, for pictures and tests.
    pub fn mark_missing_for_scene(&mut self, column: &str, cx: &mut Context<Self>) {
        if let Some(field) = self
            .fields
            .iter_mut()
            .find(|field| field.spec.column == column)
        {
            field.missing = true;
            cx.notify();
        }
    }

    /// Closes the form without running anything.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.running {
            return;
        }
        cx.emit(ActionFormEvent::Closed);
    }

    /// Builds the input from the filled fields, or marks the needed ones left empty.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.running {
            return;
        }
        self.refusal = None;
        let values: Vec<Option<Json>> = self
            .fields
            .iter()
            .map(|field| action_field_value(field, cx))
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
        let mut input = JsonMap::new();
        for (field, value) in self.fields.iter().zip(values) {
            if let Some(value) = value {
                input.insert(field.spec.column.clone(), value);
            }
        }
        let _ = window;
        cx.emit(ActionFormEvent::Submitted {
            input: Json::Object(input),
        });
    }

    /// Remembers that a person changed a value, so a needed note goes away.
    fn value_changed(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.ignore_changes > 0 {
            self.ignore_changes -= 1;
            return;
        }
        let mut changed = self.refusal.take().is_some();
        if let Some(field) = self.fields.get_mut(index)
            && field.missing
        {
            field.missing = false;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    /// Which place in the tab order a field starts at.
    fn target_of_field(&self, field_index: usize) -> usize {
        let mut target = 0;
        for field in self.fields.iter().take(field_index) {
            target += match field.control {
                ActionControl::Moment { .. } => 2,
                _ => 1,
            };
        }
        target
    }

    /// Makes every control again, switched off when `disabled` is true, keeping its value.
    fn rebuild_controls(&mut self, disabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        let today = today_utc();
        let snapshots: Vec<ActionSnapshot> = self
            .fields
            .iter()
            .map(|field| snapshot_action_control(&field.control, cx))
            .collect();
        self._subscriptions.clear();
        self._focus_links.clear();
        for (index, (field, snapshot)) in self.fields.iter_mut().zip(snapshots).enumerate() {
            let (control, mut subscriptions, mut focus_links) = make_action_control(
                index,
                &field.spec,
                &today,
                disabled,
                Some(snapshot),
                window,
                cx,
            );
            self._subscriptions.append(&mut subscriptions);
            self._focus_links.append(&mut focus_links);
            field.control = control;
        }
    }

    /// The places the keyboard moves through with Tab, in order.
    fn tab_order(&self, cx: &App) -> Vec<ActionFocusTarget> {
        let mut targets = Vec::new();
        for field in &self.fields {
            match &field.control {
                ActionControl::Text { input, tab } => targets.push(ActionFocusTarget {
                    anchor: tab.clone(),
                    target: input.focus_handle(cx),
                }),
                ActionControl::LongText { input } => {
                    let handle = input.focus_handle(cx);
                    targets.push(ActionFocusTarget {
                        anchor: handle.clone(),
                        target: handle,
                    });
                }
                ActionControl::Number { input } => {
                    let handle = input.focus_handle(cx);
                    targets.push(ActionFocusTarget {
                        anchor: handle.clone(),
                        target: handle,
                    });
                }
                ActionControl::Date { picker } => {
                    let handle = picker.focus_handle(cx);
                    targets.push(ActionFocusTarget {
                        anchor: handle.clone(),
                        target: handle,
                    });
                }
                ActionControl::Moment {
                    picker,
                    time,
                    time_tab,
                } => {
                    let picker_handle = picker.focus_handle(cx);
                    targets.push(ActionFocusTarget {
                        anchor: picker_handle.clone(),
                        target: picker_handle,
                    });
                    targets.push(ActionFocusTarget {
                        anchor: time_tab.clone(),
                        target: time.focus_handle(cx),
                    });
                }
                ActionControl::Flag { tick } => {
                    let handle = tick.focus_handle(cx);
                    targets.push(ActionFocusTarget {
                        anchor: handle.clone(),
                        target: handle,
                    });
                }
                ActionControl::Choice { pick } => {
                    let handle = pick.focus_handle(cx);
                    targets.push(ActionFocusTarget {
                        anchor: handle.clone(),
                        target: handle,
                    });
                }
            }
        }
        targets.push(ActionFocusTarget {
            anchor: self.submit_focus.clone(),
            target: self.submit_focus.clone(),
        });
        targets.push(ActionFocusTarget {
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
        if self.running {
            return;
        }
        if self.submit_focus.contains_focused(window, cx) {
            self.submit(window, cx);
        } else if self.cancel_focus.contains_focused(window, cx) {
            self.cancel(cx);
        }
    }

    /// Enter in an empty one-line field does what the filled button does.
    fn on_text_enter(
        &mut self,
        _: &blank_ui::text_input::Enter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.running {
            self.submit(window, cx);
        }
    }

    /// Esc closes the form and keeps nothing.
    fn on_dismiss(&mut self, _: &Dismiss, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.running {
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
        if !self.running {
            self.cancel(cx);
        }
        cx.stop_propagation();
    }

    /// Draws one field's label and control.
    fn render_field(&self, field: &ActionField, window: &Window, cx: &App) -> Div {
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
                    .text_body()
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
                    .gap(px(18.0))
                    .child(label)
                    .child(div().flex_1().min_w_0().child(action_control_element(
                        field,
                        window,
                        cx,
                        self.running,
                    ))),
            );
        if field.missing {
            column = column.child(
                div()
                    .pl(px(122.0))
                    .text_meta()
                    .text_color(colors.bad)
                    .child("This needs a value."),
            );
        }
        column
    }
}

/// Draws the box a one-line field sits in, 28 high, in the field look.
fn text_box(cx: &App, focused: bool, disabled: bool) -> Div {
    let colors = cx.theme().colors;
    let mut box_ = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .h(px(CONTROL_HEIGHT))
        .px(px(9.0))
        .rounded(px(CORNER_CONTROL))
        .border_1()
        .border_color(if focused { colors.focus } else { colors.edge })
        .bg(colors.field)
        .overflow_hidden()
        .text_body()
        .text_color(if disabled { colors.off } else { colors.ink });
    if focused {
        box_ = box_.shadow(vec![
            BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
        ]);
    }
    box_
}

/// Draws the control a field's kind uses, in the compact size.
fn action_control_element(
    field: &ActionField,
    window: &Window,
    cx: &App,
    disabled: bool,
) -> AnyElement {
    match &field.control {
        ActionControl::Text { input, tab } => {
            if disabled {
                return div()
                    .w_full()
                    .child(text_box(cx, false, true).child(input.read(cx).text().to_string()))
                    .into_any_element();
            }
            let focused = input.focus_handle(cx).is_focused(window);
            div()
                .w_full()
                .track_focus(tab)
                .child(text_box(cx, focused, false).child(input.clone()))
                .into_any_element()
        }
        ActionControl::LongText { input } => div().w_full().child(input.clone()).into_any_element(),
        ActionControl::Number { input } => div().w_full().child(input.clone()).into_any_element(),
        ActionControl::Date { picker } => div().w_full().child(picker.clone()).into_any_element(),
        ActionControl::Moment {
            picker,
            time,
            time_tab,
        } => {
            let time_field = if disabled {
                div()
                    .w(px(96.0))
                    .child(text_box(cx, false, true).child(time.read(cx).text().to_string()))
            } else {
                let focused = time.focus_handle(cx).is_focused(window);
                div()
                    .w(px(96.0))
                    .track_focus(time_tab)
                    .child(text_box(cx, focused, false).child(time.clone()))
            };
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().min_w_0().child(picker.clone()))
                .child(time_field)
                .into_any_element()
        }
        ActionControl::Flag { tick } => div()
            .flex()
            .items_center()
            .h(px(CONTROL_HEIGHT))
            .child(tick.clone())
            .into_any_element(),
        ActionControl::Choice { pick } => div().w_full().child(pick.clone()).into_any_element(),
    }
}

/// What a control holds right now, so it can be made again with the same value.
fn snapshot_action_control(control: &ActionControl, cx: &App) -> ActionSnapshot {
    match control {
        ActionControl::Text { input, .. } => {
            ActionSnapshot::Text(input.read(cx).text().to_string())
        }
        ActionControl::LongText { input } => {
            ActionSnapshot::LongText(input.read(cx).text().to_string())
        }
        ActionControl::Number { input } => {
            ActionSnapshot::Number(input.read(cx).text().to_string())
        }
        ActionControl::Date { picker } => ActionSnapshot::Date(picker.read(cx).day()),
        ActionControl::Moment { picker, time, .. } => ActionSnapshot::Moment {
            day: picker.read(cx).day(),
            time: time.read(cx).text().to_string(),
        },
        ActionControl::Flag { tick } => ActionSnapshot::Flag(tick.read(cx).is_ticked()),
        ActionControl::Choice { pick } => {
            ActionSnapshot::Choice(pick.read(cx).chosen().map(str::to_string))
        }
    }
}

/// Gives a newly made control the value it held before.
fn apply_action_snapshot(
    control: &mut ActionControl,
    snapshot: ActionSnapshot,
    cx: &mut Context<ActionForm>,
) {
    match (control, snapshot) {
        (ActionControl::Text { input, .. }, ActionSnapshot::Text(text)) => {
            input.update(cx, |input, cx| input.set_text(text, cx));
        }
        (ActionControl::LongText { input }, ActionSnapshot::LongText(text)) => {
            input.update(cx, |input, cx| input.set_text(text, cx));
        }
        (ActionControl::Number { input }, ActionSnapshot::Number(text)) => {
            input.update(cx, |input, cx| {
                input.set_value((!text.is_empty()).then_some(text.as_str()), cx)
            });
        }
        (ActionControl::Date { picker }, ActionSnapshot::Date(day)) => {
            picker.update(cx, |picker, cx| picker.set_day(day.as_deref(), cx));
        }
        (
            ActionControl::Moment { picker, time, .. },
            ActionSnapshot::Moment {
                day,
                time: time_text,
            },
        ) => {
            picker.update(cx, |picker, cx| picker.set_day(day.as_deref(), cx));
            time.update(cx, |time, cx| time.set_text(time_text, cx));
        }
        (ActionControl::Flag { tick }, ActionSnapshot::Flag(ticked)) => {
            tick.update(cx, |tick, cx| tick.set_ticked(ticked, cx));
        }
        (ActionControl::Choice { pick }, ActionSnapshot::Choice(chosen)) => {
            pick.update(cx, |pick, cx| {
                pick.set_chosen(chosen.map(SharedString::from), cx)
            });
        }
        _ => {}
    }
}

/// Reads the value a field holds as JSON, or `None` when it is empty.
fn action_field_value(field: &ActionField, cx: &App) -> Option<Json> {
    match &field.control {
        ActionControl::Text { input, .. } => {
            let text = input.read(cx).text().to_string();
            (!text.is_empty()).then_some(Json::String(text))
        }
        ActionControl::LongText { input } => {
            let text = input.read(cx).text().to_string();
            (!text.is_empty()).then_some(Json::String(text))
        }
        ActionControl::Number { input } => {
            let text = input.read(cx).value()?;
            parse_json(&text).filter(|value| value.is_number())
        }
        ActionControl::Date { picker } => picker.read(cx).day().map(Json::String),
        ActionControl::Moment { picker, time, .. } => {
            let day = picker.read(cx).day()?;
            let typed = time.read(cx).text().trim().to_string();
            let time = if typed.is_empty() {
                "00:00".to_string()
            } else {
                normalize_time(&typed).unwrap_or(typed)
            };
            Some(Json::String(format!("{day}T{time}:00")))
        }
        ActionControl::Flag { tick } => Some(Json::Bool(tick.read(cx).is_ticked())),
        ActionControl::Choice { pick } => pick
            .read(cx)
            .chosen()
            .map(|chosen| Json::String(chosen.to_string())),
    }
}

/// Builds one field's control and its event subscriptions.
fn make_action_control(
    index: usize,
    spec: &FieldSpec,
    today: &str,
    disabled: bool,
    snapshot: Option<ActionSnapshot>,
    window: &mut Window,
    cx: &mut Context<ActionForm>,
) -> (ActionControl, Vec<Subscription>, Vec<Subscription>) {
    let mut focus_links = Vec::new();
    let mut control = match spec.kind {
        // File fields are left out of the action form before controls are made.
        FieldKind::File
        | FieldKind::Text
        | FieldKind::Email
        | FieldKind::Phone
        | FieldKind::Web
        | FieldKind::Link => {
            let input = cx.new(|cx| TextInput::new(window, cx));
            let tab = cx.focus_handle().tab_stop(!disabled);
            let focus_input = input.clone();
            focus_links.push(cx.on_focus(&tab, window, move |_this, window, cx| {
                focus_input.focus_handle(cx).focus(window, cx);
            }));
            ActionControl::Text { input, tab }
        }
        FieldKind::LongText => {
            let input = cx.new(|cx| {
                LongTextInput::new(window, cx)
                    .with_max_lines(4)
                    .disabled(disabled)
            });
            ActionControl::LongText { input }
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
                builder
            });
            ActionControl::Number { input }
        }
        FieldKind::Date => {
            let picker = cx.new(|cx| {
                DatePicker::new(window, cx)
                    .with_size(FieldSize::Compact)
                    .with_today(today)
                    .with_clearable(!spec.required)
                    .disabled(disabled)
            });
            ActionControl::Date { picker }
        }
        FieldKind::Moment => {
            let picker = cx.new(|cx| {
                DatePicker::new(window, cx)
                    .with_size(FieldSize::Compact)
                    .with_today(today)
                    .with_clearable(!spec.required)
                    .disabled(disabled)
            });
            let time = cx.new(|cx| TextInput::new(window, cx).with_placeholder("14:30"));
            let time_tab = cx.focus_handle().tab_stop(!disabled);
            let focus_time = time.clone();
            focus_links.push(cx.on_focus(&time_tab, window, move |_this, window, cx| {
                focus_time.focus_handle(cx).focus(window, cx);
            }));
            ActionControl::Moment {
                picker,
                time,
                time_tab,
            }
        }
        FieldKind::Flag => {
            let tick = cx.new(|cx| TickBox::new(cx).with_disabled(disabled));
            ActionControl::Flag { tick }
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
                    .with_choices(choices)
                    .with_disabled(disabled);
                if required { pick.with_no_none() } else { pick }
            });
            ActionControl::Choice { pick }
        }
    };
    if let Some(snapshot) = snapshot {
        apply_action_snapshot(&mut control, snapshot, cx);
    }
    let subscriptions = subscribe_action_control(&control, index, window, cx);
    (control, subscriptions, focus_links)
}

/// Subscribes to a control's events once its starting value is in place.
fn subscribe_action_control(
    control: &ActionControl,
    index: usize,
    window: &mut Window,
    cx: &mut Context<ActionForm>,
) -> Vec<Subscription> {
    let mut subscriptions = Vec::new();
    match control {
        ActionControl::Text { input, .. } => {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this: &mut ActionForm, _, event: &TextInputEvent, window, cx| match event {
                    TextInputEvent::Changed => this.value_changed(index, cx),
                    TextInputEvent::Submitted(_) => this.submit(window, cx),
                },
            ));
        }
        ActionControl::LongText { input } => {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this: &mut ActionForm, _, event: &LongTextInputEvent, window, cx| match event
                {
                    LongTextInputEvent::Changed => this.value_changed(index, cx),
                    LongTextInputEvent::Submitted(_) => this.submit(window, cx),
                    LongTextInputEvent::Cancelled => this.cancel(cx),
                },
            ));
        }
        ActionControl::Number { input } => {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this: &mut ActionForm, _, event: &NumberFieldEvent, window, cx| match event {
                    NumberFieldEvent::Changed => this.value_changed(index, cx),
                    NumberFieldEvent::Submitted(_) => this.submit(window, cx),
                    NumberFieldEvent::Cancelled => this.cancel(cx),
                },
            ));
        }
        ActionControl::Date { picker } => {
            subscriptions.push(cx.subscribe_in(
                picker,
                window,
                move |this: &mut ActionForm, _, event: &DatePickerEvent, _window, cx| match event {
                    DatePickerEvent::Picked(_) | DatePickerEvent::Cleared => {
                        this.value_changed(index, cx)
                    }
                    DatePickerEvent::Closed => {}
                },
            ));
        }
        ActionControl::Moment { picker, time, .. } => {
            subscriptions.push(cx.subscribe_in(
                picker,
                window,
                move |this: &mut ActionForm, _, event: &DatePickerEvent, _window, cx| match event {
                    DatePickerEvent::Picked(_) | DatePickerEvent::Cleared => {
                        this.value_changed(index, cx)
                    }
                    DatePickerEvent::Closed => {}
                },
            ));
            subscriptions.push(cx.subscribe_in(
                time,
                window,
                move |this: &mut ActionForm, _, event: &TextInputEvent, window, cx| match event {
                    TextInputEvent::Changed => this.value_changed(index, cx),
                    TextInputEvent::Submitted(_) => this.submit(window, cx),
                },
            ));
        }
        ActionControl::Flag { tick } => {
            subscriptions.push(cx.subscribe_in(
                tick,
                window,
                move |this: &mut ActionForm, _, _: &TickBoxEvent, _window, cx| {
                    this.value_changed(index, cx);
                },
            ));
        }
        ActionControl::Choice { pick } => {
            subscriptions.push(cx.subscribe_in(
                pick,
                window,
                move |this: &mut ActionForm, _, event: &PickListEvent, _window, cx| {
                    if let PickListEvent::Picked(_) = event {
                        this.value_changed(index, cx);
                    }
                },
            ));
        }
    }
    subscriptions
}

impl Render for ActionForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        if self.controls_disabled != self.running {
            let disabled = self.running;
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
        let mut fields = div().flex().flex_col().gap(px(8.0));
        for line_index in 0..count.div_ceil(2) {
            let mut line = div().flex().gap(px(18.0));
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

        let buttons = div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .id("sheet-action-form-submit-focus")
                    .track_focus(&self.submit_focus)
                    .key_context("SheetActionFormButton")
                    .child(
                        Button::new("sheet-action-form-submit", self.label.clone())
                            .working(self.running)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
            .child(
                div()
                    .id("sheet-action-form-cancel-focus")
                    .track_focus(&self.cancel_focus)
                    .key_context("SheetActionFormButton")
                    .child(
                        Button::new("sheet-action-form-cancel", "Cancel")
                            .quiet()
                            .disabled(self.running)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                    ),
            );

        let mut footer = div().mt(px(12.0)).flex().flex_col();
        if let Some(refusal) = &self.refusal {
            footer = footer.child(
                div()
                    .mb(px(8.0))
                    .max_w(px(560.0))
                    .text_meta()
                    .text_color(colors.bad)
                    .child(refusal.clone()),
            );
        }
        footer = footer.child(buttons);

        div()
            .id("sheet-action-form")
            .flex_none()
            .flex()
            .flex_col()
            .py(px(10.0))
            .px(px(15.0))
            .rounded(px(CORNER_CONTAINER))
            .border_1()
            .border_color(colors.edge)
            .bg(colors.band)
            .text_body()
            .text_color(colors.ink)
            .key_context("SheetActionForm")
            .on_action(cx.listener(Self::on_next_focus))
            .on_action(cx.listener(Self::on_prev_focus))
            .on_action(cx.listener(Self::on_activate))
            .on_action(cx.listener(Self::on_text_enter))
            .on_action(cx.listener(Self::on_dismiss))
            .on_action(cx.listener(Self::on_closed_pick_escape))
            .child(fields)
            .child(footer)
    }
}

impl SheetView {
    /// Closes an open action form and the sentence beside the buttons.
    pub(crate) fn close_action_form(&mut self, cx: &mut Context<Self>) {
        let had = self.actions.form.take().is_some() || self.actions.refusal.take().is_some();
        if had {
            cx.notify();
        }
    }

    /// Opens an action's form without a server, for pictures.
    pub fn preview_open_action(&mut self, act: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self
            .actions
            .offered
            .iter()
            .find(|action| action.act == act)
            .cloned()
        else {
            return;
        };
        let form = cx.new(|cx| ActionForm::new(window, action.label.clone(), action.ask, cx));
        let events = cx.subscribe(&form, |_: &mut SheetView, _, _: &ActionFormEvent, _| {});
        self.actions.form = Some(OpenActionForm {
            act: action.act,
            form,
            _events: events,
        });
        self.actions.refusal = None;
        cx.notify();
    }

    /// Fills one field of the open action form, for pictures.
    pub fn preview_action_fill(&mut self, column: &str, value: &str, cx: &mut Context<Self>) {
        if let Some(open) = self.actions.form.as_ref() {
            let form = open.form.clone();
            form.update(cx, |form, cx| form.fill_for_scene(column, value, cx));
        }
    }

    /// Marks one field of the open action form as needing a value, for pictures.
    pub fn preview_action_missing(&mut self, column: &str, cx: &mut Context<Self>) {
        if let Some(open) = self.actions.form.as_ref() {
            let form = open.form.clone();
            form.update(cx, |form, cx| form.mark_missing_for_scene(column, cx));
        }
    }

    /// Shows a refusal in the open form or under the row of buttons, for pictures.
    pub fn preview_action_refusal(&mut self, sentence: &str, cx: &mut Context<Self>) {
        if let Some(open) = self.actions.form.as_ref() {
            let form = open.form.clone();
            form.update(cx, |form, cx| form.show_refusal(sentence.to_string(), cx));
            self.actions.refusal = None;
        } else {
            self.actions.refusal = Some(sentence.to_string());
        }
        cx.notify();
    }

    /// Shows an action running right now, with its buttons switched off, for pictures.
    pub fn preview_action_running(&mut self, cx: &mut Context<Self>) {
        self.actions.running = true;
        self.actions.running_index = Some(0);
        if let Some(open) = self.actions.form.as_ref() {
            let form = open.form.clone();
            form.update(cx, |form, cx| form.set_running(true, cx));
        }
        cx.notify();
    }

    /// Opens the sheet's action menu, for pictures.
    pub fn preview_action_menu_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.actions.menu.clone() else {
            return;
        };
        let handle = menu.focus_handle(cx);
        window.defer(cx, move |window, cx| {
            handle.focus(window, cx);
            handle.dispatch_action(&blank_ui::row_menu::Activate, window, cx);
        });
    }

    /// A click or Enter on an action's button.
    pub(crate) fn click_action(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.actions.running {
            return;
        }
        let Some(action) = self.actions.offered.get(index).cloned() else {
            return;
        };
        self.actions.refusal = None;
        if let Some(email) = &action.email {
            self.actions.form = None;
            cx.emit(SheetEvent::WriteEmail(crate::sheet_emails::draft_of_email(
                email,
            )));
            return;
        }
        if let Some(whom) = action.whatsapp {
            self.actions.form = None;
            cx.emit(SheetEvent::WhatsApp(whom));
            return;
        }
        if action.ask.is_empty() {
            self.actions.form = None;
            self.run_action(action.act, Json::Object(JsonMap::new()), window, cx);
            return;
        }
        self.group_add.close_group_form(cx);
        if self
            .actions
            .form
            .as_ref()
            .is_some_and(|open| open.act == action.act)
        {
            self.actions.form = None;
            cx.notify();
            return;
        }
        self.actions.form = None;
        let act = action.act.clone();
        let ask = action.ask.clone();
        let label = action.label.clone();
        let form = cx.new(|cx| ActionForm::new(window, label, ask, cx));
        let events = cx.subscribe_in(
            &form,
            window,
            move |this: &mut SheetView, _, event: &ActionFormEvent, window, cx| match event {
                ActionFormEvent::Submitted { input } => {
                    this.run_action(act.clone(), input.clone(), window, cx);
                }
                ActionFormEvent::Closed => {
                    this.actions.form = None;
                    cx.notify();
                }
            },
        );
        self.actions.form = Some(OpenActionForm {
            act: action.act,
            form,
            _events: events,
        });
        cx.notify();
    }

    /// Runs an action from this sheet with the input its form built.
    pub(crate) fn run_action(
        &mut self,
        act: String,
        input: Json,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.actions.running {
            return;
        }
        let Some(store) = self.store_handle() else {
            self.action_abort(window, cx);
            return;
        };
        let Some(at) = self.sheet_origin() else {
            self.action_abort(window, cx);
            return;
        };
        self.actions.running = true;
        self.actions.running_index = self
            .actions
            .offered
            .iter()
            .position(|action| action.act == act);
        if let Some(open) = self.actions.form.as_ref() {
            open.form.update(cx, |form, cx| form.set_running(true, cx));
        }
        cx.notify();
        tracing::info!(act = %act, "running an action from a sheet");
        let _ = window;
        let Some(task) = store.read(cx).act(Origin::Sheet { at }, &act, input, cx) else {
            self.action_abort(window, cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            if result.is_err() {
                tracing::warn!("an action from a sheet did not answer");
            }
            this.update(cx, |this, cx| this.action_done(result, cx))
                .ok();
        })
        .detach();
    }

    /// Puts an action that could not start back as it was and says so.
    fn action_abort(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.action_refused(
            "Blank could not do this. Nothing was changed.".to_string(),
            cx,
        );
    }

    /// Shows why an action was refused, in the form when one is open or under the buttons.
    fn action_refused(&mut self, sentence: String, cx: &mut Context<Self>) {
        self.actions.running = false;
        self.actions.running_index = None;
        if let Some(open) = self.actions.form.as_ref() {
            open.form.update(cx, |form, cx| {
                form.set_running(false, cx);
                form.show_refusal(sentence, cx);
            });
            self.actions.refusal = None;
        } else {
            self.actions.refusal = Some(sentence);
        }
        cx.notify();
    }

    /// Takes the answer to an action run from this sheet.
    fn action_done(&mut self, result: anyhow::Result<Changed>, cx: &mut Context<Self>) {
        match result {
            Ok(Changed {
                done: true,
                change,
                said,
                ..
            }) => {
                self.actions.running = false;
                self.actions.running_index = None;
                self.actions.form = None;
                self.actions.refusal = None;
                let words = said
                    .filter(|words| !words.is_empty())
                    .unwrap_or_else(|| "Done".to_string());
                cx.emit(SheetEvent::Told {
                    words,
                    tone: ToastTone::Good,
                    undo: change,
                });
                cx.notify();
            }
            Ok(Changed {
                done: false,
                refusal,
                ..
            }) => {
                let sentence = refusal.unwrap_or_else(|| {
                    "This could not be done, and nothing was changed.".to_string()
                });
                self.action_refused(sentence, cx);
            }
            Err(_) => self.action_abort_after_run(cx),
        }
    }

    /// Says an action run got no answer.
    fn action_abort_after_run(&mut self, cx: &mut Context<Self>) {
        self.action_refused(
            "Blank could not do this. Nothing was changed.".to_string(),
            cx,
        );
    }
}
