//! The menu on a column's name, the Columns list and the add-column form.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use blank_core::{ListColumn, ListLook};
use blank_theme::ActiveTheme;
use blank_ui::{
    Button, PickChoice, PickList, PickListEvent, RowMenu, RowMenuEvent, RowMenuItem, TextInput,
    TextInputEvent, TextStyles, ToastTone,
    motion::{Leave, QUICK, Side},
    sizes,
};
use gpui::{
    Anchor, AnchoredPositionMode, AnyElement, App, Bounds, Context, Div, Entity, EventEmitter,
    FocusHandle, Focusable, IntoElement, Pixels, Render, SharedString, Stateful, Subscription,
    Window, anchored, canvas, deferred, div, point, prelude::*, px,
};

use crate::actions::{Dismiss, FormActivate, FormNext, FormPrev, MoveDown, MoveUp, OpenRow};

use super::ListView;

/// One column's menu and the subscription to what is taken from it.
struct ColumnMenuEntry {
    menu: Entity<RowMenu>,
    _events: Subscription,
}

/// A column being renamed in place in the header row.
struct RenameState {
    /// The view column name being renamed.
    column: String,
    /// The field holding the name being typed.
    input: Entity<TextInput>,
    /// Tells when the field's text changed or Enter was pressed.
    _events: Subscription,
    /// Saves the new name when the field leaves the keys.
    _blur: Subscription,
}

/// The open Columns list and the subscription to what is chosen from it.
struct PopupEntry {
    list: Entity<ColumnsList>,
    _events: Subscription,
}

/// The open add-column form and the subscription to what it asks.
struct AddColumnFormEntry {
    form: Entity<AddColumnForm>,
    _events: Subscription,
}

/// What a list view keeps for arranging its columns.
#[derive(Default)]
pub(super) struct ColumnState {
    /// The view column name the pointer is over in the header row.
    hovered: Option<String>,
    /// Each column's menu, made the first time its mark is shown.
    menus: Rc<RefCell<HashMap<String, ColumnMenuEntry>>>,
    /// The field renaming a column in place, when one is open.
    rename: Option<RenameState>,
    /// The open Columns list, when one is shown.
    popup: Option<PopupEntry>,
    /// The Columns list that just closed, while it fades out.
    closing_popup: Option<Entity<ColumnsList>>,
    /// Where the Columns action stands on screen, for anchoring its list under it.
    action_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// The tab stop of the Columns action.
    action_focus: Rc<RefCell<Option<FocusHandle>>>,
    /// The open form for adding a column, when one is shown.
    add_form: Option<AddColumnFormEntry>,
    /// The workspace's lists, for a window without a store to fill the form's list
    /// pick-list.
    available_lists: Vec<(String, String)>,
    /// A column whose menu the picture tool asks to see open.
    pending_menu: RefCell<Option<String>>,
}

/// What the Columns list tells its list.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ColumnsListEvent {
    /// Show the hidden column with this view name again.
    Show(String),
    /// Put the list back as it was built.
    Reset,
    /// Open the form for a new column.
    AddColumn,
    /// The list was closed without choosing anything.
    Closed,
}

impl EventEmitter<ColumnsListEvent> for ColumnsList {}

/// One line of the Columns list.
enum ColumnsItem {
    /// A hidden column to show again.
    Hidden { column: String, label: String },
    /// A quiet line that cannot be chosen.
    Quiet(&'static str),
    /// A hairline between parts.
    Separator,
    /// Put the list back as it was built.
    Reset,
    /// Open the form for a new column.
    Add,
}

/// The short list anchored under the Columns action: each hidden column to show again,
/// Reset columns when the list has a look, and Add column.
struct ColumnsList {
    focus_handle: FocusHandle,
    items: Vec<ColumnsItem>,
    active: Option<usize>,
    leave: Leave<()>,
    skip_appear: bool,
    side: Side,
}

impl ColumnsList {
    /// Builds the list for the hidden columns and whether the list has a look.
    fn new(
        hidden: Vec<(String, String)>,
        has_look: bool,
        instant: bool,
        side: Side,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut items = Vec::new();
        if hidden.is_empty() {
            items.push(ColumnsItem::Quiet("No hidden columns."));
        } else {
            for (column, label) in hidden {
                items.push(ColumnsItem::Hidden { column, label });
            }
        }
        if has_look {
            items.push(ColumnsItem::Separator);
            items.push(ColumnsItem::Reset);
        }
        items.push(ColumnsItem::Separator);
        items.push(ColumnsItem::Add);
        let active = (0..items.len()).find(|&index| actionable(&items[index]));
        Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            items,
            active,
            leave: Leave::new().distance(4.0).appear(4.0, QUICK),
            skip_appear: instant,
            side,
        }
    }

    /// Starts fading the list out.
    fn begin_close(&mut self, cx: &mut Context<Self>) {
        self.leave.close(cx);
    }

    /// The first item that can be taken.
    fn first_enabled(&self) -> Option<usize> {
        (0..self.items.len()).find(|&index| actionable(&self.items[index]))
    }

    /// The last item that can be taken.
    fn last_enabled(&self) -> Option<usize> {
        (0..self.items.len())
            .rev()
            .find(|&index| actionable(&self.items[index]))
    }

    /// The next item after `from` that can be taken.
    fn next_enabled(&self, from: usize) -> Option<usize> {
        ((from + 1)..self.items.len()).find(|&index| actionable(&self.items[index]))
    }

    /// The item before `from` that can be taken.
    fn prev_enabled(&self, from: usize) -> Option<usize> {
        (0..from)
            .rev()
            .find(|&index| actionable(&self.items[index]))
    }

    /// Takes the item at `index`.
    fn take(&mut self, index: usize, cx: &mut Context<Self>) {
        let event = match self.items.get(index) {
            Some(ColumnsItem::Hidden { column, .. }) => ColumnsListEvent::Show(column.clone()),
            Some(ColumnsItem::Reset) => ColumnsListEvent::Reset,
            Some(ColumnsItem::Add) => ColumnsListEvent::AddColumn,
            _ => return,
        };
        cx.emit(event);
    }

    /// Takes the item under the keys.
    fn on_activate(&mut self, _: &OpenRow, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.active {
            self.take(index, cx);
        }
        cx.stop_propagation();
    }

    /// Moves down through the items that can be taken.
    fn on_move_down(&mut self, _: &MoveDown, _window: &mut Window, cx: &mut Context<Self>) {
        let next = match self.active {
            Some(index) => self.next_enabled(index).or(Some(index)),
            None => self.first_enabled(),
        };
        if next != self.active {
            self.active = next;
            cx.notify();
        }
        cx.stop_propagation();
    }

    /// Moves up through the items that can be taken.
    fn on_move_up(&mut self, _: &MoveUp, _window: &mut Window, cx: &mut Context<Self>) {
        let previous = match self.active {
            Some(index) => self.prev_enabled(index).or(Some(index)),
            None => self.last_enabled(),
        };
        if previous != self.active {
            self.active = previous;
            cx.notify();
        }
        cx.stop_propagation();
    }

    /// Closes the list with Esc.
    fn on_dismiss(&mut self, _: &Dismiss, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(ColumnsListEvent::Closed);
        cx.stop_propagation();
    }

    /// Closes the list when the pointer is pressed outside it.
    fn on_click_outside(
        &mut self,
        _event: &gpui::MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.emit(ColumnsListEvent::Closed);
    }

    /// Notes whether the pointer is over an item that can be taken.
    fn on_item_hover(&mut self, index: usize, hovered: &bool, cx: &mut Context<Self>) {
        if *hovered && actionable(&self.items[index]) && self.active != Some(index) {
            self.active = Some(index);
            cx.notify();
        }
    }

    /// Takes an item clicked in the list and keeps the click in the list.
    fn on_item_click(&mut self, index: usize, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.take(index, cx);
    }
}

/// Whether an item of the Columns list can be taken.
fn actionable(item: &ColumnsItem) -> bool {
    matches!(
        item,
        ColumnsItem::Hidden { .. } | ColumnsItem::Reset | ColumnsItem::Add
    )
}

impl Focusable for ColumnsList {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ColumnsList {
    /// Draws the short list of columns, taking nothing while `open` is false.
    fn draw_list(&self, open: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let list_id = cx.entity_id();
        let item = |index: usize, active: bool, words: String| {
            div()
                .id(("columns-list-item", index))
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
                        .on_hover(cx.listener(move |this, hovered, _window, cx| {
                            this.on_item_hover(index, hovered, cx)
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| this.on_item_click(index, cx)))
                })
                .child(div().min_w_0().truncate().child(words))
                .into_any_element()
        };
        let entries = self
            .items
            .iter()
            .enumerate()
            .map(|(index, entry)| match entry {
                ColumnsItem::Hidden { column: _, label } => {
                    item(index, self.active == Some(index), label.clone())
                }
                ColumnsItem::Quiet(words) => div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(26.0))
                    .px(px(8.0))
                    .text_body()
                    .text_color(colors.soft)
                    .child(*words)
                    .into_any_element(),
                ColumnsItem::Separator => div()
                    .flex_none()
                    .h(px(1.0))
                    .my(px(4.0))
                    .mx(px(8.0))
                    .bg(colors.line)
                    .into_any_element(),
                ColumnsItem::Reset | ColumnsItem::Add => {
                    let words = if matches!(entry, ColumnsItem::Reset) {
                        "Reset columns"
                    } else {
                        "Add column"
                    };
                    item(index, self.active == Some(index), words.to_string())
                }
            })
            .collect::<Vec<_>>();
        div()
            .id(("columns-list", list_id))
            .occlude()
            .when(open, |this| {
                this.track_focus(&self.focus_handle)
                    .key_context("ColumnsList")
                    .on_action(cx.listener(Self::on_activate))
                    .on_action(cx.listener(Self::on_move_down))
                    .on_action(cx.listener(Self::on_move_up))
                    .on_action(cx.listener(Self::on_dismiss))
                    .on_mouse_down_out(cx.listener(Self::on_click_outside))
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
            .children(entries)
    }
}

impl Render for ColumnsList {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut leave = std::mem::take(&mut self.leave);
        if !leave.is_open() && !leave.is_leaving() {
            if self.skip_appear {
                leave.skip_next_appear();
                self.skip_appear = false;
            }
            leave.show(());
        }
        let list_id = cx.entity_id();
        let view = leave.draw(("columns-list-leave", list_id), self.side, |_, open| {
            self.draw_list(open, cx)
        });
        self.leave = leave;
        match view {
            Some(view) => view.into_any_element(),
            None => div().into_any_element(),
        }
    }
}

/// The kinds of column the add-column form offers, in a person's words and in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NewColumnKind {
    Text,
    LongText,
    Number,
    Money,
    Percent,
    Date,
    Moment,
    Flag,
    Choice,
    Link,
    Email,
    Phone,
    Web,
}

impl NewColumnKind {
    /// The thirteen kinds, in the order the form offers them.
    const ALL: [NewColumnKind; 13] = [
        NewColumnKind::Text,
        NewColumnKind::LongText,
        NewColumnKind::Number,
        NewColumnKind::Money,
        NewColumnKind::Percent,
        NewColumnKind::Date,
        NewColumnKind::Moment,
        NewColumnKind::Flag,
        NewColumnKind::Choice,
        NewColumnKind::Link,
        NewColumnKind::Email,
        NewColumnKind::Phone,
        NewColumnKind::Web,
    ];

    /// The kind's key in the pick-list.
    fn key(self) -> &'static str {
        match self {
            NewColumnKind::Text => "text",
            NewColumnKind::LongText => "long_text",
            NewColumnKind::Number => "number",
            NewColumnKind::Money => "money",
            NewColumnKind::Percent => "percent",
            NewColumnKind::Date => "date",
            NewColumnKind::Moment => "moment",
            NewColumnKind::Flag => "flag",
            NewColumnKind::Choice => "choice",
            NewColumnKind::Link => "link",
            NewColumnKind::Email => "email",
            NewColumnKind::Phone => "phone",
            NewColumnKind::Web => "web",
        }
    }

    /// The kind's words as a person reads them.
    fn words(self) -> &'static str {
        match self {
            NewColumnKind::Text => "Text",
            NewColumnKind::LongText => "Long text",
            NewColumnKind::Number => "Number",
            NewColumnKind::Money => "Money",
            NewColumnKind::Percent => "Percent",
            NewColumnKind::Date => "Date",
            NewColumnKind::Moment => "Date and time",
            NewColumnKind::Flag => "Yes or no",
            NewColumnKind::Choice => "Choice",
            NewColumnKind::Link => "Link to another list",
            NewColumnKind::Email => "Email",
            NewColumnKind::Phone => "Phone",
            NewColumnKind::Web => "Web address",
        }
    }

    /// The kind a pick-list key names, or `Text` for anything else.
    fn from_key(key: &str) -> NewColumnKind {
        NewColumnKind::ALL
            .into_iter()
            .find(|kind| kind.key() == key)
            .unwrap_or(NewColumnKind::Text)
    }
}

/// What the add-column form tells its list. It has no `Debug`, so that the words of a
/// request are never printed by accident.
#[derive(Clone, PartialEq, Eq)]
enum AddColumnFormEvent {
    /// The form was filled in and asks the AI for the column in these words.
    Asked { words: String },
    /// The form was closed without asking.
    Closed,
}

impl EventEmitter<AddColumnFormEvent> for AddColumnForm {}

/// A place the keyboard can stand in the add-column form.
struct FormFocus {
    /// The handle to look at to see whether the keyboard is in this place.
    anchor: FocusHandle,
    /// The handle to give the keyboard to.
    target: FocusHandle,
}

/// The short form for asking the AI for a new column, shown in place between the header
/// row and the first row.
struct AddColumnForm {
    /// The name people see for the list the column is for.
    list_name: String,
    /// The other lists a link column may point at, by id and name.
    lists: Vec<(String, String)>,
    /// The kind of column asked for.
    kind: NewColumnKind,
    /// The column's name.
    name: Entity<TextInput>,
    /// The tab stop of the name field.
    name_tab: FocusHandle,
    /// The kind pick-list.
    kind_pick: Entity<PickList>,
    /// The choices, when the kind is `Choice`.
    choices: Entity<TextInput>,
    /// The tab stop of the choices field.
    choices_tab: FocusHandle,
    /// The list a link column points at, when the kind is `Link`.
    list_pick: Entity<PickList>,
    /// The tab stop of the filled button.
    add_focus: FocusHandle,
    /// The tab stop of the text button.
    cancel_focus: FocusHandle,
    /// Why the column was not asked for, when the workspace could not take the request.
    refusal: Option<String>,
    /// Whether a name is needed.
    name_missing: bool,
    /// Whether two choices are needed.
    choices_missing: bool,
    /// Whether a list is needed to link to.
    list_missing: bool,
    /// Subscriptions to the form's fields.
    _subscriptions: Vec<Subscription>,
    /// Wrapper focus subscriptions for the text fields.
    _focus_links: Vec<Subscription>,
}

impl AddColumnForm {
    /// Builds the form for a column of the list `list_id`, whose name is `list_name`, with
    /// the workspace's lists to link to.
    fn new(
        window: &mut Window,
        list_id: String,
        list_name: String,
        lists: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| TextInput::new(window, cx));
        let name_tab = cx.focus_handle().tab_stop(true);
        let focus_name = name.clone();
        let name_focus = cx.on_focus(&name_tab, window, move |_this, window, cx| {
            focus_name.focus_handle(cx).focus(window, cx);
        });

        let kind_choices: Vec<PickChoice> = NewColumnKind::ALL
            .iter()
            .map(|kind| PickChoice::new(kind.key(), kind.words()))
            .collect();
        let kind_pick = cx.new(|cx| {
            PickList::new(window, cx)
                .compact()
                .with_choices(kind_choices)
                .with_chosen(NewColumnKind::Text.key())
                .with_no_none()
        });

        let choices =
            cx.new(|cx| TextInput::new(window, cx).with_placeholder("Separate them with commas"));
        let choices_tab = cx.focus_handle().tab_stop(true);
        let focus_choices = choices.clone();
        let choices_focus = cx.on_focus(&choices_tab, window, move |_this, window, cx| {
            focus_choices.focus_handle(cx).focus(window, cx);
        });

        let link_choices: Vec<PickChoice> = lists
            .iter()
            .filter(|(id, _)| *id != list_id)
            .map(|(id, name)| PickChoice::new(id.clone(), name.clone()))
            .collect();
        let list_pick = cx.new(|cx| {
            PickList::new(window, cx)
                .compact()
                .with_choices(link_choices)
                .with_placeholder("Choose a list")
                .with_no_none()
        });

        let changed_name = name.clone();
        let name_events = cx.subscribe_in(
            &name,
            window,
            move |this: &mut AddColumnForm, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Changed => {
                    let text = changed_name.read(cx).text().to_string();
                    if text.chars().count() > 60 {
                        let cut: String = text.chars().take(60).collect();
                        changed_name.update(cx, |input, cx| input.set_text(cut, cx));
                    }
                    this.name_missing = false;
                    this.refusal = None;
                    cx.notify();
                }
                TextInputEvent::Submitted(_) => this.submit(window, cx),
            },
        );
        let choices_events = cx.subscribe_in(
            &choices,
            window,
            move |this: &mut AddColumnForm, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Changed => {
                    this.choices_missing = false;
                    this.refusal = None;
                    cx.notify();
                }
                TextInputEvent::Submitted(_) => this.submit(window, cx),
            },
        );
        let kind_events = cx.subscribe_in(
            &kind_pick,
            window,
            move |this: &mut AddColumnForm, _, event: &PickListEvent, _window, cx| {
                if let PickListEvent::Picked(Some(key)) = event {
                    this.kind = NewColumnKind::from_key(key);
                    this.choices_missing = false;
                    this.list_missing = false;
                    this.refusal = None;
                    cx.notify();
                }
            },
        );
        let list_events = cx.subscribe_in(
            &list_pick,
            window,
            move |this: &mut AddColumnForm, _, event: &PickListEvent, _window, cx| {
                if let PickListEvent::Picked(_) = event {
                    this.list_missing = false;
                    this.refusal = None;
                    cx.notify();
                }
            },
        );
        Self {
            list_name,
            lists,
            kind: NewColumnKind::Text,
            name,
            name_tab,
            kind_pick,
            choices,
            choices_tab,
            list_pick,
            add_focus: cx.focus_handle().tab_stop(true),
            cancel_focus: cx.focus_handle().tab_stop(true),
            refusal: None,
            name_missing: false,
            choices_missing: false,
            list_missing: false,
            _subscriptions: vec![name_events, choices_events, kind_events, list_events],
            _focus_links: vec![name_focus, choices_focus],
        }
    }

    /// The handle to give the keys when the form opens.
    fn first_focus(&self, cx: &App) -> FocusHandle {
        self.name.focus_handle(cx)
    }

    /// Closes the form without asking for anything.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(AddColumnFormEvent::Closed);
    }

    /// Checks the form and asks the AI for the column, or says under a field what is
    /// missing.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().trim().to_string();
        let choices: Vec<String> = self
            .choices
            .read(cx)
            .text()
            .split(',')
            .map(|choice| choice.trim().to_string())
            .filter(|choice| !choice.is_empty())
            .collect();
        self.name_missing = name.is_empty();
        self.choices_missing = self.kind == NewColumnKind::Choice && choices.len() < 2;
        let picked_list = self.list_pick.read(cx).chosen().map(str::to_string);
        self.list_missing =
            self.kind == NewColumnKind::Link && picked_list.as_deref().is_none_or(str::is_empty);
        if self.name_missing || self.choices_missing || self.list_missing {
            self.refusal = None;
            let handle = if self.name_missing {
                self.name.focus_handle(cx)
            } else if self.choices_missing {
                self.choices.focus_handle(cx)
            } else {
                self.list_pick.focus_handle(cx)
            };
            window.focus(&handle, cx);
            cx.notify();
            return;
        }
        let mut words = format!(
            "Add a column named \"{}\" to the list {}.",
            name, self.list_name
        );
        words.push_str(&format!(" Kind: {}.", self.kind.words()));
        if self.kind == NewColumnKind::Choice {
            words.push_str(&format!(" The choices are: {}.", choices.join(", ")));
        }
        if self.kind == NewColumnKind::Link {
            let target = picked_list
                .as_deref()
                .and_then(|id| {
                    self.lists
                        .iter()
                        .find(|(list_id, _)| list_id == id)
                        .map(|(_, name)| name.clone())
                })
                .unwrap_or_default();
            words.push_str(&format!(" It links to the list {target}."));
        }
        words.push_str(" Show it in the list and on the sheet, and make it editable by hand.");
        cx.emit(AddColumnFormEvent::Asked { words });
    }

    /// Shows a sentence from the workspace in red in the form.
    fn show_refusal(&mut self, sentence: impl Into<String>, cx: &mut Context<Self>) {
        self.refusal = Some(sentence.into());
        cx.notify();
    }

    /// The places the keyboard moves through with Tab, in order.
    fn tab_order(&self, cx: &App) -> Vec<FormFocus> {
        let mut targets = vec![
            FormFocus {
                anchor: self.name_tab.clone(),
                target: self.name.focus_handle(cx),
            },
            FormFocus {
                anchor: self.kind_pick.focus_handle(cx),
                target: self.kind_pick.focus_handle(cx),
            },
        ];
        if self.kind == NewColumnKind::Choice {
            targets.push(FormFocus {
                anchor: self.choices_tab.clone(),
                target: self.choices.focus_handle(cx),
            });
        }
        if self.kind == NewColumnKind::Link {
            targets.push(FormFocus {
                anchor: self.list_pick.focus_handle(cx),
                target: self.list_pick.focus_handle(cx),
            });
        }
        targets.push(FormFocus {
            anchor: self.add_focus.clone(),
            target: self.add_focus.clone(),
        });
        targets.push(FormFocus {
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
        let empty_name =
            self.name.focus_handle(cx).is_focused(window) && self.name.read(cx).is_empty();
        let empty_choices = self.kind == NewColumnKind::Choice
            && self.choices.focus_handle(cx).is_focused(window)
            && self.choices.read(cx).is_empty();
        if empty_name || empty_choices {
            self.submit(window, cx);
        }
    }

    /// Esc closes the form and asks for nothing.
    fn on_dismiss(&mut self, _: &Dismiss, _window: &mut Window, cx: &mut Context<Self>) {
        self.cancel(cx);
        cx.stop_propagation();
    }

    /// Esc in a closed pick-list is passed up to the form, which closes.
    fn on_closed_pick_escape(
        &mut self,
        _: &blank_ui::pick_list::PickListEscape,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel(cx);
        cx.stop_propagation();
    }
}

/// The box a one-line field of the add-column form sits in, the quiet control height.
fn text_box(cx: &App, focused: bool) -> Div {
    let colors = cx.theme().colors;
    let mut field = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .h(px(sizes::CONTROL_HEIGHT))
        .px(px(9.0))
        .rounded(px(sizes::CORNER_CONTROL))
        .border_1()
        .border_color(if focused { colors.focus } else { colors.edge })
        .bg(colors.field)
        .overflow_hidden()
        .text_body()
        .text_color(colors.ink);
    if focused {
        field = field.shadow(vec![
            gpui::BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
        ]);
    }
    field
}

impl AddColumnForm {
    /// Draws one field's label, control and what is missing under it.
    fn render_field(&self, label: &str, error: Option<&str>, control: AnyElement, cx: &App) -> Div {
        let colors = cx.theme().colors;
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
                    .gap(px(12.0))
                    .child(
                        div()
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
                                    .child(label.to_string()),
                            ),
                    )
                    .child(div().flex_1().min_w_0().child(control)),
            );
        if let Some(error) = error {
            column = column.child(
                div()
                    .pl(px(118.0))
                    .text_meta()
                    .text_color(colors.bad)
                    .child(error.to_string()),
            );
        }
        column
    }
}

impl Render for AddColumnForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let name_focused = self.name.focus_handle(cx).is_focused(window);
        let name_control = div()
            .w_full()
            .track_focus(&self.name_tab)
            .child(text_box(cx, name_focused).child(self.name.clone()))
            .into_any_element();
        let kind_control = div()
            .w_full()
            .child(self.kind_pick.clone())
            .into_any_element();
        let choices_focused = self.choices.focus_handle(cx).is_focused(window);
        let choices_control = div()
            .w_full()
            .track_focus(&self.choices_tab)
            .child(text_box(cx, choices_focused).child(self.choices.clone()))
            .into_any_element();
        let list_control = div()
            .w_full()
            .child(self.list_pick.clone())
            .into_any_element();

        let mut fields = div().flex().flex_col();
        let name = self.render_field(
            "Name",
            self.name_missing.then_some("Give the column a name."),
            name_control,
            cx,
        );
        let kind = self.render_field("Kind", None, kind_control, cx);
        fields = fields.child(div().flex().gap(px(48.0)).child(name).child(kind));
        if self.kind == NewColumnKind::Choice {
            let choices = self.render_field(
                "Choices",
                self.choices_missing
                    .then_some("Give at least two choices, separated by commas."),
                choices_control,
                cx,
            );
            fields = fields.child(
                div()
                    .flex()
                    .gap(px(48.0))
                    .child(choices)
                    .child(div().flex_1().min_w_0()),
            );
        } else if self.kind == NewColumnKind::Link {
            let list = self.render_field(
                "List",
                self.list_missing.then_some("Pick the list it links to."),
                list_control,
                cx,
            );
            fields = fields.child(
                div()
                    .flex()
                    .gap(px(48.0))
                    .child(list)
                    .child(div().flex_1().min_w_0()),
            );
        }

        let buttons = div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .id("list-add-column-add-focus")
                    .track_focus(&self.add_focus)
                    .key_context("ListFormButton")
                    .child(
                        Button::new("list-add-column-add", "Add")
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
            .child(
                div()
                    .id("list-add-column-cancel-focus")
                    .track_focus(&self.cancel_focus)
                    .key_context("ListFormButton")
                    .child(
                        Button::new("list-add-column-cancel", "Cancel")
                            .quiet()
                            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                    ),
            );
        let mut footer = div().mt(px(12.0)).flex().flex_col();
        if let Some(refusal) = &self.refusal {
            footer = footer.child(
                div()
                    .mb(px(8.0))
                    .text_meta()
                    .text_color(colors.bad)
                    .child(refusal.clone()),
            );
        }
        footer = footer.child(buttons);

        div()
            .id("list-add-column-form")
            .flex_none()
            .flex()
            .flex_col()
            .py(px(10.0))
            .px(px(15.0))
            .mt(px(8.0))
            .mb(px(7.0))
            .mx(px(-6.0))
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
            .child(fields)
            .child(footer)
    }
}

/// The view's columns in the person's order, with every hidden column the look places
/// kept where it stands.
fn current_order(look: &ListLook, visible: &[String]) -> Vec<String> {
    let mut order: Vec<String> = look
        .order
        .iter()
        .filter(|name| visible.contains(name) || look.hidden.contains(name))
        .cloned()
        .collect();
    for name in visible {
        if !order.contains(name) {
            order.push(name.clone());
        }
    }
    order
}

/// The look with one shown column moved one place left or right among the shown columns.
/// `None` when it cannot move that way.
fn moved_look(look: &ListLook, visible: &[String], column: &str, left: bool) -> Option<ListLook> {
    let index = visible.iter().position(|name| name == column)?;
    let target = if left {
        index.checked_sub(1)?
    } else {
        index + 1
    };
    if target >= visible.len() {
        return None;
    }
    let other = &visible[target];
    let mut order = current_order(look, visible);
    let from = order.iter().position(|name| name == column)?;
    let to = order.iter().position(|name| name == other)?;
    order.swap(from, to);
    Some(ListLook {
        order,
        hidden: look.hidden.clone(),
        labels: look.labels.clone(),
        view: look.view,
        per_page: look.per_page,
    })
}

/// The look with one shown column hidden, keeping the place it had among the others so
/// showing it again puts it back there.
fn hidden_look(look: &ListLook, visible: &[String], column: &str) -> ListLook {
    let order = current_order(look, visible);
    let mut hidden = look.hidden.clone();
    if !hidden.iter().any(|name| name == column) {
        hidden.push(column.to_string());
    }
    ListLook {
        order,
        hidden,
        labels: look.labels.clone(),
        view: look.view,
        per_page: look.per_page,
    }
}

impl ColumnState {
    /// Forgets the hovered column and every column's menu, so they are made again.
    pub(super) fn show(&mut self) {
        self.hovered = None;
        self.menus.borrow_mut().clear();
        self.rename = None;
        self.popup = None;
        self.closing_popup = None;
        self.add_form = None;
        *self.pending_menu.borrow_mut() = None;
    }

    /// Drops everything the header row was showing, when the list is cleared.
    pub(super) fn clear(&mut self) {
        self.show();
    }
}

impl ListView {
    /// Draws one header cell: its label, or the field renaming it, and its menu mark when
    /// the pointer is over it or it has the keys.
    pub(super) fn column_header_cell(
        &self,
        index: usize,
        column: &ListColumn,
        width: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let room = self.rooms[index];
        let is_name = self.name_column == Some(index);
        let shift = self.columns_motion.offset(&column.name);
        if let Some(rename) = self
            .column_state
            .rename
            .as_ref()
            .filter(|rename| rename.column == column.name)
        {
            let editor = div()
                .w_full()
                .h(px(sizes::CONTROL_HEIGHT))
                .flex()
                .items_center()
                .px(px(9.0))
                .rounded(px(sizes::CORNER_CONTROL))
                .border_1()
                .border_color(colors.focus)
                .bg(colors.field)
                .shadow(vec![
                    gpui::BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
                ])
                .overflow_hidden()
                .text_body()
                .text_color(colors.ink)
                .child(rename.input.clone());
            return super::cell(room, is_name, super::column_side(column), width)
                .relative()
                .left(px(shift))
                .child(editor)
                .into_any_element();
        }
        let side = super::column_side(column);
        let mut header_cell = super::cell(room, is_name, side, width)
            .relative()
            .left(px(shift));
        header_cell = match side {
            super::Side::Left => header_cell,
            super::Side::Right => header_cell.text_right(),
            super::Side::Center => header_cell.text_center(),
        };
        header_cell = header_cell.child(self.sort_name(index, column, cx));

        let count = self.page.as_ref().map_or(0, |page| page.columns.len());
        let menu = self.ensure_column_menu(&column.name, index, count, window, cx);
        let open_now =
            self.column_state.pending_menu.borrow().as_deref() == Some(column.name.as_str());
        if open_now {
            *self.column_state.pending_menu.borrow_mut() = None;
            let handle = menu.focus_handle(cx);
            window.defer(cx, move |window, cx| {
                handle.focus(window, cx);
                handle.dispatch_action(&blank_ui::row_menu::Activate, window, cx);
            });
        }
        let menu_open = menu.read(cx).is_open();
        let menu_focused = menu.focus_handle(cx).is_focused(window);
        let hovered = self.column_state.hovered.as_deref() == Some(column.name.as_str());
        let show = hovered || menu_open || menu_focused;
        let name = column.name.clone();
        let header_cell = header_cell
            .id(("list-column-header", index))
            .on_hover(cx.listener(move |this, hovered: &bool, _window, cx| {
                let changed = if *hovered {
                    if this.column_state.hovered.as_deref() == Some(name.as_str()) {
                        false
                    } else {
                        this.column_state.hovered = Some(name.clone());
                        true
                    }
                } else if this.column_state.hovered.as_deref() == Some(name.as_str()) {
                    this.column_state.hovered = None;
                    true
                } else {
                    false
                };
                if changed {
                    cx.notify();
                }
            }))
            .child(
                div()
                    .absolute()
                    .right(px(0.0))
                    .top(px(4.0))
                    .opacity(if show { 1.0 } else { 0.0 })
                    .child(menu),
            );
        header_cell.into_any_element()
    }

    /// The menu of one column, made the first time its mark is shown.
    fn ensure_column_menu(
        &self,
        column: &str,
        index: usize,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<RowMenu> {
        if let Some(entry) = self.column_state.menus.borrow().get(column) {
            return entry.menu.clone();
        }
        let mut left = RowMenuItem::new("Move left");
        if index == 0 {
            left = left.disabled();
        }
        let mut right = RowMenuItem::new("Move right");
        if index + 1 >= count {
            right = right.disabled();
        }
        let mut hide = RowMenuItem::new("Hide");
        if count <= 1 {
            hide = hide.disabled();
        }
        let items = vec![RowMenuItem::new("Rename"), left, right, hide];
        let menu = cx.new(|cx| RowMenu::new(items, cx));
        let name = column.to_string();
        let events = cx.subscribe_in(
            &menu,
            window,
            move |this, _, event: &RowMenuEvent, window, cx| {
                let RowMenuEvent::Taken(which) = event;
                this.column_menu_taken(&name, *which, window, cx);
            },
        );
        self.column_state.menus.borrow_mut().insert(
            column.to_string(),
            ColumnMenuEntry {
                menu: menu.clone(),
                _events: events,
            },
        );
        menu
    }

    /// Takes one of the four things a column's menu offers.
    fn column_menu_taken(
        &mut self,
        column: &str,
        which: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((look, visible)) = self.page.as_ref().map(|page| {
            (
                page.look.clone(),
                page.columns
                    .iter()
                    .map(|column| column.name.clone())
                    .collect::<Vec<_>>(),
            )
        }) else {
            return;
        };
        match which {
            0 => self.start_rename(column, window, cx),
            1 => {
                if let Some(next) = moved_look(&look, &visible, column, true) {
                    self.arrange_look(next, "Moved.", cx);
                }
            }
            2 => {
                if let Some(next) = moved_look(&look, &visible, column, false) {
                    self.arrange_look(next, "Moved.", cx);
                }
            }
            3 if visible.len() > 1 => {
                let next = hidden_look(&look, &visible, column);
                self.arrange_look(next, "Hidden.", cx);
            }
            _ => {}
        }
    }

    /// Turns a column's name into a text field in place, holding its label all selected.
    fn start_rename(&mut self, column: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(label) = self
            .page
            .as_ref()
            .and_then(|page| page.columns.iter().find(|part| part.name == column))
            .map(|part| part.label.clone())
        else {
            return;
        };
        let input = cx.new(|cx| TextInput::new(window, cx));
        input.update(cx, |input, cx| {
            input.set_text(label, cx);
            input.select_all(cx);
        });
        let handle = input.focus_handle(cx);
        let name = column.to_string();
        let changed = input.clone();
        let events = cx.subscribe_in(
            &input,
            window,
            move |this: &mut ListView, _, event: &TextInputEvent, _window, cx| match event {
                TextInputEvent::Changed => {
                    let text = changed.read(cx).text().to_string();
                    if text.chars().count() > 60 {
                        let cut: String = text.chars().take(60).collect();
                        changed.update(cx, |input, cx| input.set_text(cut, cx));
                    }
                    cx.notify();
                }
                TextInputEvent::Submitted(_) => {
                    if this
                        .column_state
                        .rename
                        .as_ref()
                        .is_some_and(|rename| rename.column == name)
                    {
                        this.finish_rename(true, cx);
                    }
                }
            },
        );
        let blur_name = column.to_string();
        let blur = cx.on_blur(&handle, window, move |this: &mut ListView, _window, cx| {
            if this
                .column_state
                .rename
                .as_ref()
                .is_some_and(|rename| rename.column == blur_name)
            {
                this.finish_rename(true, cx);
            }
        });
        self.column_state.rename = Some(RenameState {
            column: column.to_string(),
            input,
            _events: events,
            _blur: blur,
        });
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Saves the name being typed, or puts back what was there, and closes the field.
    fn finish_rename(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(rename) = self.column_state.rename.take() else {
            return;
        };
        if !save {
            cx.notify();
            return;
        }
        let Some((column, current)) = self.page.as_ref().and_then(|page| {
            page.columns
                .iter()
                .find(|column| column.name == rename.column)
                .map(|column| (column.name.clone(), page.look.clone()))
        }) else {
            cx.notify();
            return;
        };
        let text = rename.input.read(cx).text().to_string();
        let label: String = text.trim().chars().take(60).collect();
        let mut labels = current.labels.clone();
        if label.is_empty() || label == column {
            labels.remove(&column);
        } else {
            labels.insert(column, label);
        }
        if labels != current.labels {
            let look = ListLook { labels, ..current };
            self.arrange_look(look, "Renamed.", cx);
        }
        cx.notify();
    }

    /// Esc gives up a rename, closes the Columns list or closes the add-column form.
    pub(super) fn dismiss_columns(&mut self, cx: &mut Context<Self>) -> bool {
        if self.column_state.popup.take().is_some() {
            cx.notify();
            return true;
        }
        if self.column_state.rename.take().is_some() {
            cx.notify();
            return true;
        }
        if self.column_state.add_form.take().is_some() {
            cx.notify();
            return true;
        }
        false
    }

    /// Puts the open add-column form between the header row and the first row.
    pub(super) fn with_add_column_form(&self, header: Div) -> Div {
        if let Some(entry) = &self.column_state.add_form {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .child(header)
                .child(entry.form.clone())
        } else {
            header
        }
    }

    /// Opens the short form for asking the AI for a new column, between the header row and
    /// the first row.
    fn open_add_column_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.column_state.add_form.is_some() {
            return;
        }
        let list_id = self.list_id.clone().unwrap_or_default();
        let (list_name, lists) = match self.store.as_ref() {
            Some(store) => {
                let store = store.read(cx);
                let lists: Vec<(String, String)> = store
                    .lists()
                    .iter()
                    .map(|list| (list.id.clone(), list.name.clone()))
                    .collect();
                let name = lists
                    .iter()
                    .find(|(id, _)| *id == list_id)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_else(|| list_id.clone());
                (name, lists)
            }
            None => (list_id.clone(), self.column_state.available_lists.clone()),
        };
        let form = cx.new(|cx| AddColumnForm::new(window, list_id, list_name, lists, cx));
        let handle = form.read(cx).first_focus(cx);
        let events = cx.subscribe_in(
            &form,
            window,
            |this: &mut ListView, _, event: &AddColumnFormEvent, _window, cx| match event {
                AddColumnFormEvent::Asked { words } => {
                    cx.emit(super::ListEvent::Asked {
                        words: words.clone(),
                    });
                }
                AddColumnFormEvent::Closed => {
                    this.close_add_column_form(cx);
                }
            },
        );
        self.column_state.add_form = Some(AddColumnFormEntry {
            form,
            _events: events,
        });
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Drops the open add-column form.
    fn close_add_column_form(&mut self, cx: &mut Context<Self>) -> bool {
        if self.column_state.add_form.take().is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }

    /// The window took the add-column request: the form closes and a toast says so.
    pub fn add_column_taken(&mut self, cx: &mut Context<Self>) {
        if self.close_add_column_form(cx) {
            self.tell("Asked your AI to add it.", ToastTone::Good, None, cx);
        }
    }

    /// The window could not take the add-column request: the sentence shows in red in the
    /// form, which stays open.
    pub fn add_column_failed(&mut self, sentence: impl Into<String>, cx: &mut Context<Self>) {
        if let Some(entry) = &self.column_state.add_form {
            entry
                .form
                .update(cx, |form, cx| form.show_refusal(sentence.into(), cx));
        }
    }

    /// Gives a window without a store the workspace's lists for the add-column form.
    pub fn set_column_lists(&mut self, lists: Vec<(String, String)>, cx: &mut Context<Self>) {
        self.column_state.available_lists = lists;
        cx.notify();
    }

    /// Sets the add-column form's name and choices, for pictures.
    pub fn fill_add_column_for_scene(&mut self, name: &str, choices: &str, cx: &mut Context<Self>) {
        if let Some(entry) = &self.column_state.add_form {
            entry.form.update(cx, |form, cx| {
                form.name.update(cx, |input, cx| input.set_text(name, cx));
                form.name_missing = false;
                form.choices
                    .update(cx, |input, cx| input.set_text(choices, cx));
                form.choices_missing = false;
                cx.notify();
            });
        }
    }

    /// Chooses a kind in the add-column form, for pictures.
    pub fn choose_add_column_kind_for_scene(&mut self, kind: &str, cx: &mut Context<Self>) {
        if let Some(entry) = &self.column_state.add_form {
            let kind = NewColumnKind::from_key(kind);
            entry.form.update(cx, |form, cx| {
                form.kind = kind;
                form.kind_pick.update(cx, |pick, cx| {
                    pick.set_chosen(Some(SharedString::from(kind.key())), cx)
                });
                cx.notify();
            });
        }
    }

    /// Shows the missing-name note under the add-column form's name, for pictures.
    pub fn show_add_column_name_missing_for_scene(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = &self.column_state.add_form {
            entry.form.update(cx, |form, cx| {
                form.name_missing = true;
                cx.notify();
            });
        }
    }

    /// Opens one column's menu, for pictures.
    pub fn open_column_menu_for_scene(&mut self, column: &str, cx: &mut Context<Self>) {
        self.column_state.hovered = Some(column.to_string());
        *self.column_state.pending_menu.borrow_mut() = Some(column.to_string());
        cx.notify();
    }

    /// Turns a column's name into its rename field, for pictures.
    pub fn start_column_rename_for_scene(
        &mut self,
        column: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_rename(column, window, cx);
    }

    /// Opens the Columns list, for pictures.
    pub fn open_columns_list_for_scene(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_columns_list(window, cx, true);
    }

    /// Opens the add-column form, for pictures.
    pub fn open_add_column_form_for_scene(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_add_column_form(window, cx);
    }

    /// Draws the quiet Columns action at the right end of the header row, and its short
    /// list anchored under it when it is open.
    pub(super) fn columns_action(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let focus = {
            let mut held = self.column_state.action_focus.borrow_mut();
            held.get_or_insert_with(|| cx.focus_handle().tab_stop(true))
                .clone()
        };
        let bounds_cell = self.column_state.action_bounds.clone();
        let action =
            div()
                .id("list-columns-action")
                .track_focus(&focus)
                .cursor_pointer()
                .text_strong()
                .text_color(colors.ink)
                .px(px(4.0))
                .py(px(2.0))
                .rounded(px(sizes::CORNER_SMALL))
                .hover(move |style| style.bg(colors.fill))
                .focus(move |style| style.bg(colors.fill))
                .on_click(cx.listener(|this, _, window, cx| this.toggle_columns_list(window, cx)))
                .on_action(cx.listener(|this, _: &OpenRow, window, cx| {
                    this.open_columns_list(window, cx, true)
                }))
                .child("Columns");
        let mut wrapper = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .ml_auto()
            .w(px(super::COLUMNS_ACTION_ROOM))
            .child(action)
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
        let shown = self
            .column_state
            .popup
            .as_ref()
            .map(|popup| &popup.list)
            .or(self.column_state.closing_popup.as_ref());
        if let Some(list) = shown {
            let position = match *self.column_state.action_bounds.borrow() {
                Some(bounds) => point(bounds.right(), bounds.bottom()),
                None => {
                    let entity = cx.entity().downgrade();
                    window.defer(cx, move |_window, cx| {
                        entity.update(cx, |_, cx| cx.notify()).ok();
                    });
                    point(px(0.0), px(0.0))
                }
            };
            wrapper = wrapper.child(
                deferred(
                    anchored()
                        .position_mode(AnchoredPositionMode::Window)
                        .anchor(Anchor::TopRight)
                        .position(position)
                        .offset(point(px(0.0), px(4.0)))
                        .snap_to_window_with_margin(px(8.0))
                        .child(list.clone()),
                )
                .with_priority(100),
            );
        }
        wrapper.into_any_element()
    }

    /// Opens the Columns list, or closes it when it is open.
    fn toggle_columns_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.column_state.popup.is_some() {
            self.close_columns_list(window, cx);
        } else {
            self.open_columns_list(window, cx, false);
        }
    }

    /// Opens the Columns list under the Columns action. `instant` opens it
    /// without motion, as a key press does.
    fn open_columns_list(&mut self, window: &mut Window, cx: &mut Context<Self>, instant: bool) {
        if self.column_state.popup.is_some() {
            return;
        }
        self.column_state.closing_popup = None;
        let Some((hidden, has_look)) = self.page.as_ref().map(|page| {
            let hidden = page
                .look
                .hidden
                .iter()
                .map(|name| (name.clone(), page.look.label_of(name)))
                .collect::<Vec<_>>();
            (hidden, !page.look.is_empty())
        }) else {
            return;
        };
        let height = (hidden.len().max(1) + 4) as f32 * 26.0;
        let below = self
            .column_state
            .action_bounds
            .borrow()
            .as_ref()
            .is_none_or(|bounds| {
                bounds.bottom() + px(4.0 + height) <= window.viewport_size().height - px(8.0)
            });
        let side = if below { Side::Below } else { Side::Above };
        let list = cx.new(|cx| ColumnsList::new(hidden, has_look, instant, side, cx));
        let handle = list.focus_handle(cx);
        let events = cx.subscribe_in(
            &list,
            window,
            |this: &mut ListView, _, event: &ColumnsListEvent, window, cx| match event {
                ColumnsListEvent::Show(column) => {
                    let column = column.clone();
                    this.close_columns_list(window, cx);
                    this.show_column(&column, cx);
                }
                ColumnsListEvent::Reset => {
                    this.close_columns_list(window, cx);
                    this.arrange_look(ListLook::default(), "Columns reset.", cx);
                }
                ColumnsListEvent::AddColumn => {
                    this.close_columns_list(window, cx);
                    this.open_add_column_form(window, cx);
                }
                ColumnsListEvent::Closed => this.close_columns_list(window, cx),
            },
        );
        self.column_state.popup = Some(PopupEntry {
            list,
            _events: events,
        });
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Closes the Columns list and puts the keys back on the Columns action.
    fn close_columns_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(popup) = self.column_state.popup.take() {
            popup.list.update(cx, |list, cx| list.begin_close(cx));
            self.column_state.closing_popup = Some(popup.list);
            if let Some(focus) = self.column_state.action_focus.borrow().clone() {
                window.focus(&focus, cx);
            }
            cx.notify();
        }
    }

    /// Shows one hidden column again, at the place the look gives it.
    fn show_column(&mut self, column: &str, cx: &mut Context<Self>) {
        let Some(look) = self.page.as_ref().map(|page| page.look.clone()) else {
            return;
        };
        let mut hidden = look.hidden.clone();
        hidden.retain(|name| name != column);
        let next = ListLook { hidden, ..look };
        self.arrange_look(next, "Shown.", cx);
    }

    /// Sends a whole look for this list to the workspace, and says how it went.
    pub(super) fn arrange_look(
        &mut self,
        look: ListLook,
        words: &'static str,
        cx: &mut Context<Self>,
    ) {
        let list = self.list_id.clone().unwrap_or_default();
        self.arrange_list(list, look, Some(words), cx);
    }

    /// Sends a whole look for `list` to the workspace. `told` names the words for a toast
    /// with Undo when it was done; a glance from a toast passes `None`.
    fn arrange_list(
        &mut self,
        list: String,
        look: ListLook,
        told: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        let before = self
            .page
            .as_ref()
            .map(|page| page.look.clone())
            .unwrap_or_default();
        let Some(asked) = self
            .store
            .as_ref()
            .and_then(|store| store.read(cx).arrange(&list, look, cx))
        else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |this, cx| {
                this.arrange_finished(&list, before, told, result, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Takes how arranging a list's columns went.
    fn arrange_finished(
        &mut self,
        list: &str,
        before: ListLook,
        told: Option<&'static str>,
        result: anyhow::Result<blank_protocol::Arranged>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(arranged) if arranged.done => {
                tracing::info!(list, "a list's columns were arranged");
                if let Some(words) = told {
                    cx.emit(super::ListEvent::Arranged {
                        list: list.to_string(),
                        words: words.to_string(),
                        before,
                    });
                }
            }
            Ok(arranged) => {
                tracing::info!(list, "a list arrangement was refused");
                let words = arranged.refusal.unwrap_or_else(|| {
                    "This could not be saved, and nothing was changed.".to_string()
                });
                self.tell(words, ToastTone::Bad, None, cx);
            }
            Err(_) => {
                tracing::warn!(list, "a list arrangement did not go through");
                self.tell(
                    "Blank could not save this. Nothing was changed.",
                    ToastTone::Bad,
                    None,
                    cx,
                );
            }
        }
    }

    /// Sends one more arrange putting back a look a toast's Undo carries, which may be
    /// for another list than the one on screen.
    pub fn arrange_again(&mut self, list: &str, look: ListLook, cx: &mut Context<Self>) {
        self.arrange_list(list.to_string(), look, None, cx);
    }
}
