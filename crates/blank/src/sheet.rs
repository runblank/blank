use std::{
    cell::Cell,
    collections::HashMap,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use blank_core::{
    ActionWhatsApp, FieldKind, FieldSpec, Json, JsonMap, Origin, QuotePiece, Sheet, SheetField,
    SheetGroup, SheetRef, parse_json,
};
use blank_protocol::{Changed, MailFolder, Options, RowValues};
use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::motion;
use blank_ui::sizes::{CONTROL_HEIGHT, CORNER_CONTROL, CORNER_SMALL};
use blank_ui::{
    BackLink, DatePicker, DatePickerEvent, FieldSize, LongTextInput, LongTextInputEvent, Mark,
    MarkKind, NumberField, NumberFieldEvent, PickChoice, PickList, PickListEvent, TextInput,
    TextInputEvent, TextStyles, TickBox, TickBoxEvent, ToastTone, WorkingRing, WorkingRingSize,
};
use gpui::{
    AnyElement, App, BoxShadow, Context, Div, Entity, EventEmitter, ExternalPaths, FocusHandle,
    Focusable, FontWeight, HighlightStyle, IntoElement, Render, ScrollHandle, SharedString,
    StyledText, Subscription, Task, UnderlineStyle, Window, div, point, prelude::*, px, relative,
    transparent_black,
};

use crate::actions::{CancelSheetEdit, EditSheetField, SheetTabNext, SheetTabPrev};
use crate::room::Room;
use crate::sheet_edit::{
    cleared_text, key_text, money_sign, normalize_time, read_moment, shown_number, stored_text,
    value_equal,
};
use crate::sheet_whatsapp::SheetWhatsApp;
use crate::store::Store;
use crate::whatsapp::Frame;

/// What a sheet tells the window.
#[derive(Clone, PartialEq, Eq)]
pub enum SheetEvent {
    /// The back link was clicked.
    Back,
    /// Something that opens another sheet was clicked.
    Opened(SheetRef),
    /// A change was saved. `words` is the toast's line, `tone` its tone, and `undo` the
    /// change to take back when there is one.
    Told {
        words: String,
        tone: ToastTone,
        undo: Option<i64>,
    },
    /// A mail, call or web address was asked to be opened.
    OpenAddress { kind: FieldKind, value: String },
    /// A file was asked to be opened.
    OpenFile { path: std::path::PathBuf },
    /// A row's file on Cloud was asked to be opened.
    OpenRowFile { at: SheetRef, value: String },
    /// An action with an email was clicked: open the writing window with what it fills in.
    WriteEmail(crate::mail_write::MailDraft),
    /// An action that writes on WhatsApp was clicked: open the chat or the template.
    WhatsApp(ActionWhatsApp),
    /// One of the record's threads was clicked: open it in Email, in Inbox or Sent.
    OpenThread { thread: i64, folder: MailFolder },
}

enum State {
    /// Nothing has been read yet.
    Reading,
    Shown(Box<Sheet>),
    /// There is no such thing.
    Missing,
    /// It could not be read. The text says why.
    Failed(String),
}

/// The focus stops of one editable field: its value and the quiet word beside it.
struct FieldHandles {
    value: FocusHandle,
    action: FocusHandle,
}

/// Where editing one field stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The stored value is being read.
    Reading,
    /// The control takes typing.
    Editing,
    /// The change was sent and its answer has not come.
    Saving,
}

/// The control a field is edited with.
enum Control {
    Text(Entity<TextInput>),
    LongText(Entity<LongTextInput>),
    Number(Entity<NumberField>),
    Date(Entity<DatePicker>),
    Moment {
        date: Entity<DatePicker>,
        time: Entity<TextInput>,
    },
    Choice(Entity<PickList>),
    Link(Entity<PickList>),
}

impl Control {
    /// The focus handle the control takes typing through first.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Control::Text(input) => input.focus_handle(cx),
            Control::LongText(input) => input.focus_handle(cx),
            Control::Number(input) => input.focus_handle(cx),
            Control::Date(picker) => picker.focus_handle(cx),
            Control::Moment { date, .. } => date.focus_handle(cx),
            Control::Choice(picker) | Control::Link(picker) => picker.focus_handle(cx),
        }
    }

    /// Whether `handle` is one of the control's own focus handles.
    fn owns_handle(&self, handle: &FocusHandle, cx: &App) -> bool {
        match self {
            Control::Text(input) => input.focus_handle(cx) == *handle,
            Control::LongText(input) => input.focus_handle(cx) == *handle,
            Control::Number(input) => input.focus_handle(cx) == *handle,
            Control::Date(picker) => picker.focus_handle(cx) == *handle,
            Control::Moment { date, time } => {
                date.focus_handle(cx) == *handle || time.focus_handle(cx) == *handle
            }
            Control::Choice(picker) | Control::Link(picker) => picker.focus_handle(cx) == *handle,
        }
    }

    /// Whether the link pick-list is open, with its search line holding the keyboard.
    fn search_open(&self, cx: &App) -> bool {
        match self {
            Control::Link(picker) => picker.read(cx).is_open(),
            _ => false,
        }
    }
}

/// The values a control holds, as editing moves from one phase to the next.
#[derive(Clone, Default, PartialEq, Eq)]
struct ControlValues {
    text: String,
    number: Option<String>,
    day: Option<String>,
    time: String,
    choice: Option<String>,
    link_key: Option<Json>,
    link_label: Option<String>,
}

impl ControlValues {
    /// The values read from a stored row value.
    fn from_stored(kind: FieldKind, stored: &Json) -> Self {
        match kind {
            FieldKind::Number | FieldKind::Money | FieldKind::Percent => Self {
                number: match stored {
                    Json::Null => None,
                    Json::Number(number) => Some(number.to_string()),
                    Json::String(text) if text.is_empty() => None,
                    other => Some(
                        other
                            .as_str()
                            .map_or_else(|| other.to_string(), str::to_string),
                    ),
                },
                ..Self::default()
            },
            FieldKind::Date => Self {
                day: match stored {
                    Json::String(text) if !text.is_empty() => Some(text.clone()),
                    _ => None,
                },
                ..Self::default()
            },
            FieldKind::Moment => {
                let parts = read_moment(stored);
                Self {
                    day: parts.day,
                    time: parts.time,
                    ..Self::default()
                }
            }
            FieldKind::Choice => Self {
                choice: match stored {
                    Json::String(text) if !text.is_empty() => Some(text.clone()),
                    _ => None,
                },
                ..Self::default()
            },
            FieldKind::Link => match stored {
                Json::Null => Self::default(),
                other => Self {
                    choice: Some(key_text(other)),
                    link_key: Some(other.clone()),
                    ..Self::default()
                },
            },
            _ => Self {
                text: stored_text(stored),
                ..Self::default()
            },
        }
    }

    /// The values read from the control the person was using.
    fn from_control(control: &Control, cx: &App) -> Self {
        match control {
            Control::Text(input) => Self {
                text: input.read(cx).text().to_string(),
                ..Self::default()
            },
            Control::LongText(input) => Self {
                text: input.read(cx).text().to_string(),
                ..Self::default()
            },
            Control::Number(input) => Self {
                number: input.read(cx).value().filter(|value| !value.is_empty()),
                ..Self::default()
            },
            Control::Date(picker) => Self {
                day: picker.read(cx).day().filter(|day| !day.is_empty()),
                ..Self::default()
            },
            Control::Moment { date, time } => Self {
                day: date.read(cx).day().filter(|day| !day.is_empty()),
                time: time.read(cx).text().to_string(),
                ..Self::default()
            },
            Control::Choice(picker) | Control::Link(picker) => Self {
                choice: picker.read(cx).chosen().map(str::to_string),
                ..Self::default()
            },
        }
    }
}

/// The control and its listeners, made together.
struct BuiltControl {
    control: Control,
    subs: Vec<Subscription>,
    blurs: Vec<Subscription>,
}

/// What is needed to make a control for a field.
struct ControlRequest<'a> {
    id: u64,
    spec: &'a FieldSpec,
    values: ControlValues,
    shown: &'a str,
    phase: Phase,
}

/// How a save was asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CommitCause {
    /// Enter or a picked value: put the keyboard back on the field when done.
    Enter,
    /// The keyboard or pointer left the control.
    Leave,
    /// Another field was clicked while this one was open.
    Switch,
}

/// One field being edited.
struct Editing {
    id: u64,
    index: usize,
    spec: FieldSpec,
    /// The field's shown value before editing, for keeping it steady after a save.
    shown: String,
    stored: Json,
    /// The values the control held when editing began, to tell an untouched field.
    original: ControlValues,
    phase: Phase,
    control: Control,
    /// The link keys and labels the options call has given, by the key's text.
    link_keys: HashMap<String, Json>,
    link_labels: HashMap<String, String>,
    /// Whether the link pick-list was open when last looked at.
    link_open: bool,
    link_options_seq: u64,
    link_search_task: Option<Task<()>>,
    /// The sentence shown under the control, when there is one.
    message: Option<String>,
    /// Whether the keyboard goes back on the field when a save ends.
    refocus: bool,
    subs: Vec<Subscription>,
    blurs: Vec<Subscription>,
}

/// A shown value kept steady after a save until the sheet is read again.
struct ShownOverride {
    old: String,
    new: String,
}

/// The tick box of one editable flag field.
struct FlagState {
    tick: Entity<TickBox>,
    _events: Subscription,
    busy: bool,
    message: Option<String>,
    /// The stored value the tick shows, or `None` until the row has been read.
    stored: Option<bool>,
    read_seq: u64,
}

/// One editable file field as the sheet last read it.
struct FileFieldState {
    adding: bool,
    adding_name: Option<String>,
    /// The file named by the field's value is not in the files folder.
    missing: bool,
}

/// What is needed to save a file field's new stored value.
struct FileChange {
    index: usize,
    old_value: String,
    new_value: String,
    column: String,
    row: blank_core::RowRef,
    at: SheetRef,
}

/// What one save asks the workspace to change.
struct SaveAsk {
    id: u64,
    index: usize,
    old_shown: String,
    new_shown: String,
    column: String,
    new_json: Json,
}

/// What a save needs to know when its answer comes.
struct SaveDone {
    id: u64,
    index: usize,
    old_shown: String,
    new_shown: String,
}

/// What the picture tool asks a preview editing state to show.
struct PreviewAsk {
    index: usize,
    stored: Json,
    typed: Option<String>,
    phase: Phase,
    message: Option<String>,
    focus: bool,
}

/// One thing's sheet: its details, what it is linked to and the words captured about it.
pub struct SheetView {
    /// The name of the place the back link returns to.
    back: SharedString,
    /// Whether the record was opened from a row of a list, so in a wide window it shows
    /// in a pane beside that list.
    from_list: bool,
    state: State,
    scroll: ScrollHandle,
    /// Where the right column of a wide sheet scrolls to.
    aside_scroll: ScrollHandle,
    /// The focus stops of each field.
    field_handles: Vec<FieldHandles>,
    /// The store changes are asked of, when there is one.
    store: Option<Entity<Store>>,
    /// Which sheet this is, as an origin for changes.
    origin: Option<SheetRef>,
    /// The one field being edited.
    editing: Option<Editing>,
    /// A field whose editing waits for the open one to finish saving.
    pending_start: Option<usize>,
    next_edit: u64,
    /// Shown values kept from flashing back while a fresh sheet is read.
    overrides: HashMap<usize, ShownOverride>,
    /// The tick boxes of editable flag fields, by field index.
    flags: HashMap<usize, FlagState>,
    /// The state of editable file fields, by field index.
    files: HashMap<usize, FileFieldState>,
    /// Sentences shown under fields at rest after an edit could not start.
    field_errors: HashMap<usize, String>,
    /// The actions the sheet offers and what is open for them.
    pub(crate) actions: crate::sheet_actions::SheetActions,
    /// The new-row form a group of the sheet can open.
    pub(crate) group_add: crate::sheet_group_add::SheetGroupAdd,
    /// Whether this drawing of the group rows stands still.
    group_snap: Cell<bool>,
    /// The person's emails with the record's addresses.
    pub(crate) emails: crate::sheet_emails::SheetEmails,
    /// The WhatsApp chats with the record's phone numbers, in a window that has WhatsApp.
    whatsapp: Option<Entity<SheetWhatsApp>>,
    /// The time words on the email lines, as last shown.
    clock_key: Option<String>,
    /// The timer that checks whether those words have changed.
    _clock: Option<Task<()>>,
    /// The room the sheet itself has on screen.
    room: Room,
}

impl EventEmitter<SheetEvent> for SheetView {}

impl SheetView {
    /// A sheet that shows nothing yet. Its back link names `back`.
    pub fn new(back: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            back: back.into(),
            from_list: false,
            state: State::Reading,
            scroll: ScrollHandle::new(),
            aside_scroll: ScrollHandle::new(),
            field_handles: Vec::new(),
            store: None,
            origin: None,
            editing: None,
            pending_start: None,
            next_edit: 0,
            overrides: HashMap::new(),
            flags: HashMap::new(),
            files: HashMap::new(),
            field_errors: HashMap::new(),
            actions: crate::sheet_actions::SheetActions::new(),
            group_add: crate::sheet_group_add::SheetGroupAdd::new(),
            group_snap: Cell::new(false),
            emails: crate::sheet_emails::SheetEmails::new(cx),
            whatsapp: None,
            clock_key: None,
            _clock: None,
            room: Room::new(),
        }
    }

    /// Checks the time words on the email lines at each new minute, and draws again only
    /// when one of them changes.
    fn watch_clock(&mut self, key: Option<String>, cx: &mut Context<Self>) {
        let Some(key) = key else {
            self.clock_key = None;
            self._clock = None;
            return;
        };
        self.clock_key = Some(key);
        if self._clock.is_some() {
            return;
        }
        self._clock = Some(cx.spawn(async move |this, cx| {
            loop {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_millis() as u64)
                    .unwrap_or(0);
                let wait = 60_000u64.saturating_sub(now % 60_000).max(1);
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
                let alive = this
                    .update(cx, |sheet, cx| {
                        let now = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|elapsed| elapsed.as_secs() as i64)
                            .unwrap_or(0);
                        let key = sheet.emails.time_key(now);
                        if sheet.clock_key != key {
                            sheet.clock_key = key;
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        }));
    }

    /// Tells the sheet its record was opened from a row of a list. In a window at least
    /// 1000 px wide it shows in a pane beside the list with its one-column form.
    pub fn set_from_list(&mut self) {
        self.from_list = true;
    }

    /// The open record's title, when a record is shown.
    pub fn title(&self) -> Option<&str> {
        match &self.state {
            State::Shown(sheet) => Some(sheet.title.as_str()),
            _ => None,
        }
    }

    /// The store changes are asked of, when the window has one.
    pub(crate) fn store_handle(&self) -> Option<Entity<Store>> {
        self.store.clone()
    }

    /// Which sheet this is, as an origin for changes.
    pub(crate) fn sheet_origin(&self) -> Option<SheetRef> {
        self.origin.clone()
    }

    /// Hands the view the store changes are asked of, which sheet it shows, and the way into
    /// WhatsApp.
    pub fn hand_over(
        &mut self,
        at: SheetRef,
        store: Option<Entity<Store>>,
        whatsapp: Frame,
        cx: &mut Context<Self>,
    ) {
        self.origin = Some(at);
        self.store = store;
        let whatsapp = cx.new(|cx| SheetWhatsApp::new(whatsapp, cx));
        cx.observe(&whatsapp, |_, _, cx| cx.notify()).detach();
        self.whatsapp = Some(whatsapp);
        cx.notify();
    }

    /// Escape: closes the topmost thing that is open in a chat on the sheet. Returns whether
    /// there was one.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let whatsapp = self.whatsapp.clone();
        whatsapp.is_some_and(|chats| chats.update(cx, |chats, cx| chats.dismiss(cx)))
    }

    /// The record's WhatsApp chats, when it has any to show.
    fn whatsapp_part(&self, top_padding: bool, cx: &App) -> Option<Div> {
        let chats = self.whatsapp.as_ref()?;
        let padding = if top_padding { px(18.0) } else { px(0.0) };
        (!chats.read(cx).is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .min_w_0()
                .pt(padding)
                .child(chats.clone())
        })
    }

    /// Shows what was read.
    pub fn show(&mut self, mut sheet: Sheet, cx: &mut Context<Self>) {
        let mut stale = Vec::new();
        for (&index, over) in &self.overrides {
            if let Some(field) = sheet.fields.get_mut(index) {
                if field.value == over.old && over.new != over.old {
                    field.value = over.new.clone();
                } else {
                    stale.push(index);
                }
            } else {
                stale.push(index);
            }
        }
        for index in stale {
            self.overrides.remove(&index);
        }
        while self.field_handles.len() < sheet.fields.len() {
            self.field_handles.push(FieldHandles {
                value: cx.focus_handle().tab_stop(true),
                action: cx.focus_handle().tab_stop(true),
            });
        }
        self.field_handles.truncate(sheet.fields.len());
        let flag_indices: Vec<usize> = sheet
            .fields
            .iter()
            .enumerate()
            .filter_map(|(index, field)| {
                field
                    .edit
                    .as_ref()
                    .is_some_and(|spec| spec.kind == FieldKind::Flag)
                    .then_some(index)
            })
            .collect();
        self.flags.retain(|index, _| flag_indices.contains(index));
        let mut flag_reads = Vec::new();
        for &index in &flag_indices {
            let column = sheet
                .fields
                .get(index)
                .and_then(|field| field.edit.as_ref())
                .map(|spec| spec.column.clone())
                .unwrap_or_default();
            if let Some(flag) = self.flags.get_mut(&index) {
                flag.read_seq = flag.read_seq.wrapping_add(1);
                let seq = flag.read_seq;
                match flag.stored {
                    Some(stored) => {
                        if !flag.busy {
                            flag.tick.update(cx, |tick, cx| {
                                tick.set_ticked(stored, cx);
                                tick.set_disabled(false, cx);
                            });
                        }
                    }
                    None => {
                        flag.tick.update(cx, |tick, cx| {
                            tick.set_ticked(false, cx);
                            tick.set_disabled(true, cx);
                        });
                    }
                }
                if !flag.busy {
                    flag_reads.push((index, seq, column));
                }
            } else {
                let tick = cx.new(|cx| TickBox::new(cx).with_ticked(false).with_disabled(true));
                let events = cx.subscribe(&tick, move |this, _, _: &TickBoxEvent, cx| {
                    this.flag_flipped(index, cx);
                });
                self.flags.insert(
                    index,
                    FlagState {
                        tick,
                        _events: events,
                        busy: false,
                        message: None,
                        stored: None,
                        read_seq: 1,
                    },
                );
                flag_reads.push((index, 1, column));
            }
        }
        let file_indices: Vec<usize> = sheet
            .fields
            .iter()
            .enumerate()
            .filter_map(|(index, field)| {
                field
                    .edit
                    .as_ref()
                    .is_some_and(|spec| spec.kind == FieldKind::File)
                    .then_some(index)
            })
            .collect();
        let on_cloud = self
            .store
            .as_ref()
            .is_some_and(|store| store.read(cx).is_on_cloud());
        self.files.retain(|index, _| file_indices.contains(index));
        for &index in &file_indices {
            let missing = if on_cloud {
                sheet.fields[index].missing
            } else {
                crate::file_field::is_missing(&sheet.fields[index].value)
            };
            self.files
                .entry(index)
                .and_modify(|state| state.missing = missing)
                .or_insert(FileFieldState {
                    adding: false,
                    adding_name: None,
                    missing,
                });
        }
        let row = sheet.row.clone();
        let offered = sheet.actions.clone();
        let emails = sheet.emails.clone();
        self.actions.sync(&offered, cx);
        if let Some(chats) = &self.whatsapp {
            chats.update(cx, |chats, cx| chats.show(&sheet, cx));
        }
        let now = cx.background_executor().now();
        if let State::Shown(old) = &self.state {
            self.group_add
                .note_rows(Some(&old.groups), &sheet.groups, now);
        } else {
            self.group_add.note_rows(None, &sheet.groups, now);
        }
        self.group_add.sync(&sheet.groups, cx);
        self.state = State::Shown(Box::new(sheet));
        self.emails.sync(emails, self.store.clone(), cx);
        if !flag_reads.is_empty()
            && let (Some(store), Some(at), Some(row)) =
                (self.store.clone(), self.origin.clone(), row)
            && let Some(task) = store.read(cx).row(row, Origin::Sheet { at }, cx)
        {
            cx.spawn(async move |this, cx| {
                let result = task.await;
                if result.is_err() {
                    tracing::warn!("a flag's stored value did not answer");
                }
                this.update(cx, |this, cx| this.flag_values_done(flag_reads, result, cx))
                    .ok();
            })
            .detach();
        }
        cx.notify();
    }

    /// Takes the stored values of the flags from the row read.
    fn flag_values_done(
        &mut self,
        reads: Vec<(usize, u64, String)>,
        result: anyhow::Result<RowValues>,
        cx: &mut Context<Self>,
    ) {
        let Ok(RowValues {
            values: Some(Json::Object(values)),
        }) = result
        else {
            return;
        };
        let mut changed = false;
        for (index, seq, column) in reads {
            let Some(flag) = self.flags.get_mut(&index) else {
                continue;
            };
            if flag.read_seq != seq || flag.busy {
                continue;
            }
            let stored = match values.get(&column) {
                Some(Json::Bool(value)) => Some(*value),
                Some(Json::Null) => Some(false),
                _ => None,
            };
            if let Some(stored) = stored {
                flag.stored = Some(stored);
                flag.tick.update(cx, |tick, cx| {
                    tick.set_ticked(stored, cx);
                    tick.set_disabled(false, cx);
                });
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }

    /// Lets a picture's flag show its stored value without a server.
    pub fn preview_flag_stored(&mut self, index: usize, stored: bool, cx: &mut Context<Self>) {
        if let Some(flag) = self.flags.get_mut(&index) {
            flag.stored = Some(stored);
            flag.read_seq = flag.read_seq.wrapping_add(1);
            flag.tick.update(cx, |tick, cx| {
                tick.set_ticked(stored, cx);
                tick.set_disabled(false, cx);
            });
            cx.notify();
        }
    }

    /// Lets a picture's file field count its file as present without a server.
    pub fn preview_file_present(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(state) = self.files.get_mut(&index) {
            state.missing = false;
            cx.notify();
        }
    }

    /// Takes a click or Space on a flag and saves the opposite of its stored value.
    fn flag_flipped(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(stored) = self
            .flags
            .get(&index)
            .filter(|flag| !flag.busy)
            .and_then(|flag| flag.stored)
        else {
            return;
        };
        let attempted = !stored;
        let Some(sheet) = self.shown() else {
            return;
        };
        let Some(field) = sheet.fields.get(index) else {
            return;
        };
        let Some(spec) = field.edit.clone() else {
            return;
        };
        let Some(row) = sheet.row.clone() else {
            return;
        };
        let Some(store) = self.store.clone() else {
            self.flag_failed(
                index,
                "Blank could not save this. Nothing was changed.".to_string(),
                cx,
            );
            return;
        };
        let Some(at) = self.origin.clone() else {
            self.flag_failed(
                index,
                "Blank could not save this. Nothing was changed.".to_string(),
                cx,
            );
            return;
        };
        if let Some(flag) = self.flags.get_mut(&index) {
            flag.busy = true;
            flag.message = None;
            flag.read_seq = flag.read_seq.wrapping_add(1);
            flag.tick.update(cx, |tick, cx| {
                tick.set_ticked(attempted, cx);
                tick.set_disabled(true, cx);
            });
        }
        cx.notify();
        let mut set = JsonMap::new();
        set.insert(spec.column.clone(), Json::Bool(attempted));
        let mut change = JsonMap::new();
        change.insert("op".to_string(), Json::String("update".to_string()));
        change.insert("table".to_string(), Json::String(row.table.clone()));
        change.insert("key".to_string(), row.key.clone());
        change.insert("set".to_string(), Json::Object(set));
        let change = Json::Object(change);
        let origin = Origin::Sheet { at };
        let old_shown = if stored { "Yes" } else { "No" }.to_string();
        let new_shown = if attempted { "Yes" } else { "No" }.to_string();
        tracing::info!(table = %row.table, "changing a flag on a sheet by hand");
        let Some(task) = store.read(cx).change(origin, vec![change], cx) else {
            self.flag_failed(
                index,
                "Blank could not save this. Nothing was changed.".to_string(),
                cx,
            );
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            if result.is_err() {
                tracing::warn!("a flag change from a sheet did not answer");
            }
            this.update(cx, |this, cx| {
                this.flag_done(index, attempted, old_shown, new_shown, result, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Takes the answer to a flag change.
    fn flag_done(
        &mut self,
        index: usize,
        value: bool,
        old_shown: String,
        new_shown: String,
        result: anyhow::Result<Changed>,
        cx: &mut Context<Self>,
    ) {
        if !self.flags.contains_key(&index) {
            return;
        }
        match result {
            Ok(Changed {
                done: true, change, ..
            }) => {
                if let Some(flag) = self.flags.get_mut(&index) {
                    flag.busy = false;
                    flag.stored = Some(value);
                    flag.read_seq = flag.read_seq.wrapping_add(1);
                    flag.tick.update(cx, |tick, cx| {
                        tick.set_ticked(value, cx);
                        tick.set_disabled(false, cx);
                    });
                }
                if new_shown != old_shown {
                    self.overrides.insert(
                        index,
                        ShownOverride {
                            old: old_shown,
                            new: new_shown,
                        },
                    );
                }
                cx.emit(SheetEvent::Told {
                    words: "Saved.".to_string(),
                    tone: ToastTone::Good,
                    undo: change,
                });
                cx.notify();
            }
            Ok(Changed {
                done: false,
                refusal,
                ..
            }) => self.flag_failed(
                index,
                refusal.unwrap_or_else(|| {
                    "This could not be saved, and nothing was changed.".to_string()
                }),
                cx,
            ),
            Err(_) => self.flag_failed(
                index,
                "Blank could not save this. Nothing was changed.".to_string(),
                cx,
            ),
        }
    }

    /// Puts a refused flag back to its stored value and says why it could not be saved.
    fn flag_failed(&mut self, index: usize, message: String, cx: &mut Context<Self>) {
        if let Some(flag) = self.flags.get_mut(&index) {
            flag.busy = false;
            flag.message = Some(message);
            match flag.stored {
                Some(stored) => flag.tick.update(cx, |tick, cx| {
                    tick.set_ticked(stored, cx);
                    tick.set_disabled(false, cx);
                }),
                None => flag.tick.update(cx, |tick, cx| {
                    tick.set_ticked(false, cx);
                    tick.set_disabled(true, cx);
                }),
            }
        }
        cx.notify();
    }

    /// Says there is no such thing.
    pub fn miss(&mut self, cx: &mut Context<Self>) {
        self.state = State::Missing;
        cx.notify();
    }

    /// Says why the sheet could not be read.
    pub fn fail(&mut self, reason: impl Into<String>, cx: &mut Context<Self>) {
        self.state = State::Failed(reason.into());
        cx.notify();
    }

    /// What it shows, once something was read.
    pub fn shown(&self) -> Option<&Sheet> {
        match &self.state {
            State::Shown(sheet) => Some(sheet.as_ref()),
            _ => None,
        }
    }

    /// Puts the keyboard on one editable field at rest. The picture tool uses this.
    pub fn preview_focus_field(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handles) = self.field_handles.get(index) {
            let handle = handles.value.clone();
            window.focus(&handle, cx);
            cx.notify();
        }
    }

    /// Starts editing a field from a stored value without a server. The picture tool
    /// uses this.
    pub fn preview_edit(
        &mut self,
        index: usize,
        stored: Json,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preview_build(
            PreviewAsk {
                index,
                stored,
                typed: None,
                phase: Phase::Editing,
                message: None,
                focus: true,
            },
            window,
            cx,
        );
    }

    /// Shows a field being edited with the person's typed value and a sentence under it.
    /// The picture tool uses this.
    pub fn preview_refused(
        &mut self,
        index: usize,
        stored: Json,
        typed: &str,
        sentence: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preview_build(
            PreviewAsk {
                index,
                stored,
                typed: Some(typed.to_string()),
                phase: Phase::Editing,
                message: Some(sentence.to_string()),
                focus: false,
            },
            window,
            cx,
        );
    }

    /// Shows a field while its change is being saved. The picture tool uses this.
    pub fn preview_saving(
        &mut self,
        index: usize,
        stored: Json,
        typed: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preview_build(
            PreviewAsk {
                index,
                stored,
                typed: Some(typed.to_string()),
                phase: Phase::Saving,
                message: None,
                focus: false,
            },
            window,
            cx,
        );
    }

    /// Builds an editing state for a preview without asking the store.
    fn preview_build(&mut self, ask: PreviewAsk, window: &mut Window, cx: &mut Context<Self>) {
        let PreviewAsk {
            index,
            stored,
            typed,
            phase,
            message,
            focus,
        } = ask;
        let Some(sheet) = self.shown() else {
            return;
        };
        let Some(field) = sheet.fields.get(index) else {
            return;
        };
        let Some(spec) = field.edit.clone() else {
            return;
        };
        let shown = field.value.clone();
        self.next_edit = self.next_edit.wrapping_add(1);
        let id = self.next_edit;
        let mut values = ControlValues::from_stored(spec.kind, &stored);
        if let Some(typed) = typed {
            match spec.kind {
                FieldKind::Number | FieldKind::Money | FieldKind::Percent => {
                    values.number = Some(typed);
                }
                _ => values.text = typed,
            }
        }
        let mut link_keys = HashMap::new();
        let mut link_labels = HashMap::new();
        if spec.kind == FieldKind::Link
            && let Some(key) = values.choice.clone()
        {
            let label = if shown.is_empty() {
                key.clone()
            } else {
                shown.clone()
            };
            link_keys.insert(key.clone(), stored.clone());
            link_labels.insert(key.clone(), label.clone());
            values.link_key = Some(stored.clone());
            values.link_label = Some(label);
        }
        let original = values.clone();
        let built = self.build_control(
            ControlRequest {
                id,
                spec: &spec,
                values,
                shown: &shown,
                phase,
            },
            window,
            cx,
        );
        self.editing = Some(Editing {
            id,
            index,
            spec,
            shown,
            stored,
            original: original.clone(),
            phase,
            control: built.control,
            link_keys,
            link_labels,
            link_open: false,
            link_options_seq: 0,
            link_search_task: None,
            message,
            refocus: focus,
            subs: built.subs,
            blurs: built.blurs,
        });
        if focus {
            self.focus_editing(id, window, cx);
        }
        cx.notify();
    }

    /// Opens the open control's list or month. The picture tool uses this.
    pub fn preview_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.as_ref() else {
            return;
        };
        match &editing.control {
            Control::Choice(picker) | Control::Link(picker) => {
                let picker = picker.clone();
                picker.update(cx, |picker, cx| picker.open(window, cx));
            }
            Control::Date(picker) => {
                let picker = picker.clone();
                picker.update(cx, |picker, cx| picker.open(window, cx));
            }
            Control::Moment { date, .. } => {
                let date = date.clone();
                date.update(cx, |date, cx| date.open(window, cx));
            }
            _ => {}
        }
    }

    /// Gives a link pick-list choices and a search text without a server, and opens it.
    /// The picture tool uses this.
    pub fn preview_link_options(
        &mut self,
        options: Vec<(String, String)>,
        search: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editing) = self.editing.as_mut() else {
            return;
        };
        let mut choices = Vec::with_capacity(options.len());
        let mut keys = Vec::with_capacity(options.len());
        let mut labels = Vec::with_capacity(options.len());
        for (key, label) in options {
            keys.push((key.clone(), Json::String(key.clone())));
            labels.push((key.clone(), label.clone()));
            choices.push(PickChoice::new(key, label));
        }
        editing.link_keys.extend(keys);
        editing.link_labels.extend(labels);
        let picker = match &editing.control {
            Control::Link(picker) => Some(picker.clone()),
            _ => None,
        };
        if let Some(picker) = picker {
            picker.update(cx, |picker, cx| {
                picker.set_choices(choices, cx);
                picker.open(window, cx);
                if let Some(search) = search {
                    picker.set_search_text(search, cx);
                }
            });
        }
        cx.notify();
    }

    /// Whether the focused thing on the sheet takes typed text: a one-line field, a number
    /// field, a multi-line field, or a link pick-list's open search line.
    pub fn has_text_keyboard(&self, window: &Window, cx: &App) -> bool {
        let Some(editing) = self.editing.as_ref() else {
            return false;
        };
        if editing.phase != Phase::Editing {
            return false;
        }
        let Some(focused) = window.focused(cx) else {
            return false;
        };
        match &editing.control {
            Control::Text(input) => input.focus_handle(cx) == focused,
            Control::LongText(input) => input.focus_handle(cx) == focused,
            Control::Number(input) => input.focus_handle(cx) == focused,
            Control::Moment { time, .. } => time.focus_handle(cx) == focused,
            Control::Link(picker) => picker.read(cx).is_open(),
            Control::Date(_) | Control::Choice(_) => false,
        }
    }

    /// Puts the keyboard on the control of the field being edited.
    fn focus_editing(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.as_ref() else {
            return;
        };
        if editing.id != id || editing.phase != Phase::Editing {
            return;
        }
        let handle = editing.control.focus_handle(cx);
        window.focus(&handle, cx);
        match &editing.control {
            Control::Text(input) => input.update(cx, |input, cx| input.select_all(cx)),
            Control::LongText(input) => input.update(cx, |input, cx| input.select_all(cx)),
            Control::Number(input) => input.update(cx, |input, cx| input.select_all(cx)),
            Control::Date(_) | Control::Moment { .. } | Control::Choice(_) | Control::Link(_) => {}
        }
    }

    /// Makes the control for the kind of field and listens to what it says.
    fn build_control(
        &mut self,
        ask: ControlRequest<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> BuiltControl {
        let ControlRequest {
            id,
            spec,
            values,
            shown,
            phase,
        } = ask;
        let enabled = phase == Phase::Editing;
        match spec.kind {
            FieldKind::Number | FieldKind::Money | FieldKind::Percent => {
                let kind = spec.kind;
                let number = values.number;
                let sign = (kind == FieldKind::Money)
                    .then(|| money_sign(shown))
                    .flatten();
                let input = cx.new(|cx| {
                    let mut field = NumberField::new(window, cx)
                        .with_size(FieldSize::Compact)
                        .disabled(!enabled);
                    match kind {
                        FieldKind::Money => {
                            field = field.with_decimals(2);
                            if let Some(sign) = sign {
                                field = field.money(sign);
                            }
                        }
                        FieldKind::Percent => field = field.with_suffix("%"),
                        _ => {}
                    }
                    field.with_value(number.as_deref())
                });
                let mut subs = Vec::new();
                let mut blurs = Vec::new();
                if enabled {
                    subs.push(cx.subscribe_in(
                        &input,
                        window,
                        move |this: &mut SheetView, _, event: &NumberFieldEvent, window, cx| {
                            match event {
                                NumberFieldEvent::Changed => this.edit_value_changed(id, cx),
                                NumberFieldEvent::Submitted(_) => {
                                    this.commit_editing(id, CommitCause::Enter, window, cx)
                                }
                                NumberFieldEvent::Cancelled => {
                                    this.cancel_editing_by_id(id, window, cx)
                                }
                            }
                        },
                    ));
                    let handle = input.focus_handle(cx);
                    blurs.push(cx.on_blur(&handle, window, move |this, window, cx| {
                        this.control_blurred(id, window, cx)
                    }));
                }
                BuiltControl {
                    control: Control::Number(input),
                    subs,
                    blurs,
                }
            }
            FieldKind::Date => {
                let today = self
                    .store
                    .as_ref()
                    .and_then(|store| store.read(cx).date().map(str::to_string))
                    .unwrap_or_default();
                let day = values.day;
                let clearable = !spec.required;
                let picker = cx.new(|cx| {
                    DatePicker::new(window, cx)
                        .with_today(&today)
                        .with_day(day.as_deref())
                        .with_clearable(clearable)
                        .with_size(FieldSize::Compact)
                        .disabled(!enabled)
                });
                let mut subs = Vec::new();
                let mut blurs = Vec::new();
                if enabled {
                    subs.push(cx.subscribe_in(
                        &picker,
                        window,
                        move |this: &mut SheetView, _, event: &DatePickerEvent, window, cx| {
                            match event {
                                DatePickerEvent::Picked(_) | DatePickerEvent::Cleared => {
                                    this.commit_editing(id, CommitCause::Enter, window, cx)
                                }
                                DatePickerEvent::Closed => {}
                            }
                        },
                    ));
                    let handle = picker.focus_handle(cx);
                    blurs.push(cx.on_blur(&handle, window, move |this, window, cx| {
                        this.control_blurred(id, window, cx)
                    }));
                }
                BuiltControl {
                    control: Control::Date(picker),
                    subs,
                    blurs,
                }
            }
            FieldKind::Moment => {
                let today = self
                    .store
                    .as_ref()
                    .and_then(|store| store.read(cx).date().map(str::to_string))
                    .unwrap_or_default();
                let day = values.day;
                let time_text = values.time;
                let clearable = !spec.required;
                let date = cx.new(|cx| {
                    DatePicker::new(window, cx)
                        .with_today(&today)
                        .with_day(day.as_deref())
                        .with_clearable(clearable)
                        .with_size(FieldSize::Compact)
                        .disabled(!enabled)
                });
                let time = cx.new(|cx| {
                    let mut input = TextInput::new(window, cx);
                    if !time_text.is_empty() {
                        input.set_text(time_text.clone(), cx);
                    }
                    input
                });
                let mut subs = Vec::new();
                let mut blurs = Vec::new();
                if enabled {
                    subs.push(cx.subscribe_in(
                        &date,
                        window,
                        move |this: &mut SheetView, _, event: &DatePickerEvent, window, cx| {
                            match event {
                                DatePickerEvent::Picked(_) | DatePickerEvent::Cleared => {
                                    this.commit_editing(id, CommitCause::Enter, window, cx)
                                }
                                DatePickerEvent::Closed => {}
                            }
                        },
                    ));
                    subs.push(cx.subscribe_in(
                        &time,
                        window,
                        move |this: &mut SheetView, _, event: &TextInputEvent, window, cx| {
                            match event {
                                TextInputEvent::Changed => this.edit_value_changed(id, cx),
                                TextInputEvent::Submitted(_) => {
                                    this.commit_editing(id, CommitCause::Enter, window, cx)
                                }
                            }
                        },
                    ));
                    let date_handle = date.focus_handle(cx);
                    blurs.push(cx.on_blur(&date_handle, window, move |this, window, cx| {
                        this.control_blurred(id, window, cx)
                    }));
                    let time_handle = time.focus_handle(cx);
                    blurs.push(cx.on_blur(&time_handle, window, move |this, window, cx| {
                        this.control_blurred(id, window, cx)
                    }));
                }
                BuiltControl {
                    control: Control::Moment { date, time },
                    subs,
                    blurs,
                }
            }
            FieldKind::Choice => {
                let choices: Vec<PickChoice> = spec
                    .choices
                    .iter()
                    .map(|choice| PickChoice::new(choice.clone(), choice.clone()))
                    .collect();
                let chosen = values.choice;
                let required = spec.required;
                let picker = cx.new(|cx| {
                    let mut picker = PickList::new(window, cx)
                        .with_choices(choices)
                        .compact()
                        .with_disabled(!enabled);
                    if required {
                        picker = picker.with_no_none();
                    }
                    if let Some(chosen) = chosen {
                        picker = picker.with_chosen(chosen);
                    }
                    picker
                });
                let mut subs = Vec::new();
                let mut blurs = Vec::new();
                if enabled {
                    subs.push(cx.subscribe_in(
                        &picker,
                        window,
                        move |this: &mut SheetView, _, event: &PickListEvent, window, cx| {
                            match event {
                                PickListEvent::Picked(_) => {
                                    this.commit_editing(id, CommitCause::Enter, window, cx)
                                }
                                PickListEvent::SearchChanged(_) | PickListEvent::Closed => {}
                            }
                        },
                    ));
                    let handle = picker.focus_handle(cx);
                    blurs.push(cx.on_blur(&handle, window, move |this, window, cx| {
                        this.control_blurred(id, window, cx)
                    }));
                }
                BuiltControl {
                    control: Control::Choice(picker),
                    subs,
                    blurs,
                }
            }
            FieldKind::Link => {
                let required = spec.required;
                let chosen = values.choice;
                let choices = match (&chosen, &values.link_label) {
                    (Some(key), Some(label)) => vec![PickChoice::new(key.clone(), label.clone())],
                    _ => Vec::new(),
                };
                let loading = phase == Phase::Reading;
                let picker = cx.new(|cx| {
                    let mut picker = PickList::new(window, cx)
                        .with_choices(choices)
                        .compact()
                        .with_search(true)
                        .with_loading(loading)
                        .with_disabled(!enabled);
                    if required {
                        picker = picker.with_no_none();
                    }
                    if let Some(chosen) = chosen {
                        picker = picker.with_chosen(chosen);
                    }
                    picker
                });
                let mut subs = Vec::new();
                let mut blurs = Vec::new();
                if enabled {
                    subs.push(cx.subscribe_in(
                        &picker,
                        window,
                        move |this: &mut SheetView, _, event: &PickListEvent, window, cx| {
                            match event {
                                PickListEvent::Picked(_) => {
                                    this.commit_editing(id, CommitCause::Enter, window, cx)
                                }
                                PickListEvent::SearchChanged(_) => this.link_search_changed(id, cx),
                                PickListEvent::Closed => {}
                            }
                        },
                    ));
                    subs.push(cx.observe(&picker, move |this, picker, cx| {
                        this.link_picker_changed(id, &picker, cx)
                    }));
                    let handle = picker.focus_handle(cx);
                    blurs.push(cx.on_blur(&handle, window, move |this, window, cx| {
                        this.control_blurred(id, window, cx)
                    }));
                }
                BuiltControl {
                    control: Control::Link(picker),
                    subs,
                    blurs,
                }
            }
            FieldKind::LongText => {
                let text = values.text;
                let input = cx.new(|cx| {
                    LongTextInput::new(window, cx)
                        .with_max_lines(6)
                        .with_text(text)
                        .disabled(!enabled)
                });
                let mut subs = Vec::new();
                let mut blurs = Vec::new();
                if enabled {
                    subs.push(cx.subscribe_in(
                        &input,
                        window,
                        move |this: &mut SheetView, _, event: &LongTextInputEvent, window, cx| {
                            match event {
                                LongTextInputEvent::Changed => this.edit_value_changed(id, cx),
                                LongTextInputEvent::Submitted(_) => {
                                    this.commit_editing(id, CommitCause::Enter, window, cx)
                                }
                                LongTextInputEvent::Cancelled => {
                                    this.cancel_editing_by_id(id, window, cx)
                                }
                            }
                        },
                    ));
                    let handle = input.focus_handle(cx);
                    blurs.push(cx.on_blur(&handle, window, move |this, window, cx| {
                        this.control_blurred(id, window, cx)
                    }));
                }
                BuiltControl {
                    control: Control::LongText(input),
                    subs,
                    blurs,
                }
            }
            _ => {
                let text = values.text;
                let input = cx.new(|cx| {
                    let mut input = TextInput::new(window, cx);
                    if !text.is_empty() {
                        input.set_text(text.clone(), cx);
                    }
                    input
                });
                let mut subs = Vec::new();
                let mut blurs = Vec::new();
                if enabled {
                    subs.push(cx.subscribe_in(
                        &input,
                        window,
                        move |this: &mut SheetView, _, event: &TextInputEvent, window, cx| {
                            match event {
                                TextInputEvent::Changed => this.edit_value_changed(id, cx),
                                TextInputEvent::Submitted(_) => {
                                    this.commit_editing(id, CommitCause::Enter, window, cx)
                                }
                            }
                        },
                    ));
                    let handle = input.focus_handle(cx);
                    blurs.push(cx.on_blur(&handle, window, move |this, window, cx| {
                        this.control_blurred(id, window, cx)
                    }));
                }
                BuiltControl {
                    control: Control::Text(input),
                    subs,
                    blurs,
                }
            }
        }
    }

    /// Starts editing the field at `index`: reads its stored value first.
    fn begin_edit(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((ed_index, ed_phase, ed_id)) = self
            .editing
            .as_ref()
            .map(|editing| (editing.index, editing.phase, editing.id))
        {
            if ed_index == index {
                return;
            }
            match ed_phase {
                Phase::Reading => {
                    self.editing = None;
                    self.pending_start = None;
                    cx.notify();
                }
                Phase::Saving => {
                    self.pending_start = Some(index);
                    return;
                }
                Phase::Editing => {
                    self.pending_start = Some(index);
                    self.commit_editing(ed_id, CommitCause::Switch, window, cx);
                    return;
                }
            }
        }
        self.field_errors.remove(&index);
        let Some(sheet) = self.shown() else {
            return;
        };
        let Some(field) = sheet.fields.get(index) else {
            return;
        };
        let Some(spec) = field.edit.clone() else {
            return;
        };
        if !matches!(
            spec.kind,
            FieldKind::Text
                | FieldKind::LongText
                | FieldKind::Email
                | FieldKind::Phone
                | FieldKind::Web
                | FieldKind::Number
                | FieldKind::Money
                | FieldKind::Percent
                | FieldKind::Date
                | FieldKind::Moment
                | FieldKind::Choice
                | FieldKind::Link
        ) {
            return;
        }
        let Some(row) = sheet.row.clone() else {
            return;
        };
        let shown = field.value.clone();
        let Some(store) = self.store.clone() else {
            return;
        };
        let Some(at) = self.origin.clone() else {
            return;
        };
        self.next_edit = self.next_edit.wrapping_add(1);
        let id = self.next_edit;
        let built = self.build_control(
            ControlRequest {
                id,
                spec: &spec,
                values: ControlValues::default(),
                shown: &shown,
                phase: Phase::Reading,
            },
            window,
            cx,
        );
        self.editing = Some(Editing {
            id,
            index,
            spec,
            shown,
            stored: Json::Null,
            original: ControlValues::default(),
            phase: Phase::Reading,
            control: built.control,
            link_keys: HashMap::new(),
            link_labels: HashMap::new(),
            link_open: false,
            link_options_seq: 0,
            link_search_task: None,
            message: None,
            refocus: false,
            subs: built.subs,
            blurs: built.blurs,
        });
        cx.notify();
        let asked = store.read(cx).row(row, Origin::Sheet { at }, cx);
        match asked {
            Some(task) => {
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    this.update_in(cx, |this, window, cx| {
                        this.row_read_done(id, result, window, cx)
                    })
                    .ok();
                })
                .detach();
            }
            None => self.row_read_failed(
                id,
                "Blank could not save this. Nothing was changed.".to_string(),
                window,
                cx,
            ),
        }
    }

    /// Takes the stored value of the row, or says editing could not start.
    fn row_read_done(
        &mut self,
        id: u64,
        result: anyhow::Result<RowValues>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .editing
            .as_ref()
            .is_some_and(|editing| editing.id == id && editing.phase == Phase::Reading)
        {
            return;
        }
        let (values, failure) = match result {
            Ok(RowValues {
                values: Some(Json::Object(values)),
            }) => (Some(values), None),
            Ok(_) => (
                None,
                Some("This could not be saved, and nothing was changed.".to_string()),
            ),
            Err(_) => (
                None,
                Some("Blank could not save this. Nothing was changed.".to_string()),
            ),
        };
        let Some(values) = values else {
            self.row_read_failed(
                id,
                failure.unwrap_or_else(|| {
                    "This could not be saved, and nothing was changed.".to_string()
                }),
                window,
                cx,
            );
            return;
        };
        let Some(mut editing) = self.editing.take() else {
            return;
        };
        let stored = values
            .get(&editing.spec.column)
            .cloned()
            .unwrap_or(Json::Null);
        editing.stored = stored.clone();
        let mut values = ControlValues::from_stored(editing.spec.kind, &stored);
        if editing.spec.kind == FieldKind::Link
            && let Some(key) = values.choice.clone()
        {
            let label = if editing.shown.is_empty() {
                key.clone()
            } else {
                editing.shown.clone()
            };
            editing.link_keys.insert(key.clone(), stored.clone());
            editing.link_labels.insert(key.clone(), label.clone());
            values.link_key = Some(stored.clone());
            values.link_label = Some(label);
        }
        editing.original = values.clone();
        let built = self.build_control(
            ControlRequest {
                id,
                spec: &editing.spec,
                values,
                shown: &editing.shown,
                phase: Phase::Editing,
            },
            window,
            cx,
        );
        editing.control = built.control;
        editing.subs = built.subs;
        editing.blurs = built.blurs;
        editing.phase = Phase::Editing;
        self.editing = Some(editing);
        self.focus_editing(id, window, cx);
        cx.notify();
    }

    /// Says editing could not start because the row could not be read.
    fn row_read_failed(
        &mut self,
        id: u64,
        message: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .editing
            .as_ref()
            .filter(|editing| editing.id == id && editing.phase == Phase::Reading)
            .map(|editing| editing.index)
        else {
            return;
        };
        self.pending_start = None;
        self.field_errors.insert(index, message);
        self.finish_editing(true, window, cx);
    }

    /// Ends editing without sending anything.
    fn finish_editing(&mut self, focus_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.take() else {
            return;
        };
        if focus_back && let Some(handles) = self.field_handles.get(editing.index) {
            window.focus(&handles.value, cx);
        }
        cx.notify();
    }

    /// Starts editing the field that waited for the one just saved.
    fn start_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.pending_start.take()
            && self.editing.is_none()
        {
            self.begin_edit(index, window, cx);
        }
    }

    /// The person changed the control's value: any sentence under it goes away.
    fn edit_value_changed(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(editing) = self.editing.as_mut()
            && editing.id == id
            && editing.phase == Phase::Editing
            && editing.message.take().is_some()
        {
            cx.notify();
        }
    }

    /// The keyboard left the control: save what is there.
    fn control_blurred(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.as_ref() else {
            return;
        };
        if editing.id != id || editing.phase != Phase::Editing {
            return;
        }
        if window
            .focused(cx)
            .as_ref()
            .is_some_and(|focused| editing.control.owns_handle(focused, cx))
        {
            return;
        }
        if editing.control.search_open(cx) && window.focused(cx).is_some() {
            return;
        }
        self.commit_editing(id, CommitCause::Leave, window, cx);
    }

    /// Saves or ends the open field, by what its control holds.
    fn commit_editing(
        &mut self,
        id: u64,
        cause: CommitCause,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editing) = self.editing.as_ref() else {
            return;
        };
        if editing.id != id || editing.phase != Phase::Editing {
            return;
        }
        let kind = editing.spec.kind;
        let mut values = ControlValues::from_control(&editing.control, cx);
        let link_keys = editing.link_keys.clone();
        let link_labels = editing.link_labels.clone();
        if kind == FieldKind::Link {
            values.link_key = values
                .choice
                .as_ref()
                .and_then(|key| link_keys.get(key).cloned())
                .or_else(|| values.link_key.clone());
            values.link_label = values
                .choice
                .as_ref()
                .map(|key| link_labels.get(key).cloned().unwrap_or_else(|| key.clone()));
        }
        let required = editing.spec.required;
        let original = editing.original.clone();
        let stored = editing.stored.clone();
        let column = editing.spec.column.clone();
        let index = editing.index;
        let old_shown = editing.shown.clone();
        if values == original {
            let focus_back = matches!(cause, CommitCause::Enter);
            self.finish_editing(focus_back, window, cx);
            self.start_pending(window, cx);
            return;
        }
        let mut unchanged_moment = false;
        let (new_json, new_shown) = match kind {
            FieldKind::Number | FieldKind::Money | FieldKind::Percent => {
                let number = values
                    .number
                    .clone()
                    .filter(|number| !number.trim().is_empty());
                if required && number.is_none() {
                    self.show_edit_message("This needs a value.", cx);
                    return;
                }
                let new_json = match &number {
                    Some(text) => match parse_json(text).filter(|json| json.is_number()) {
                        Some(json) => json,
                        None => {
                            self.show_edit_message(
                                "This could not be saved, and nothing was changed.",
                                cx,
                            );
                            return;
                        }
                    },
                    None => Json::Null,
                };
                let shown = match &number {
                    Some(text) => shown_number(kind, text, &old_shown),
                    None => String::new(),
                };
                (new_json, shown)
            }
            FieldKind::Date => {
                let day = values.day.clone().filter(|day| !day.is_empty());
                if required && day.is_none() {
                    self.show_edit_message("This needs a value.", cx);
                    return;
                }
                let new_json = match &day {
                    Some(day) => Json::String(day.clone()),
                    None => Json::Null,
                };
                (new_json, day.unwrap_or_default())
            }
            FieldKind::Moment => {
                let day = values.day.clone().filter(|day| !day.is_empty());
                if required && day.is_none() {
                    self.show_edit_message("This needs a value.", cx);
                    return;
                }
                match day {
                    None => (Json::Null, String::new()),
                    Some(day) => {
                        let typed = values.time.trim();
                        let time = if typed.is_empty() {
                            "00:00".to_string()
                        } else {
                            match normalize_time(typed) {
                                Some(time) => time,
                                None => {
                                    self.show_edit_message(
                                        "This could not be saved, and nothing was changed.",
                                        cx,
                                    );
                                    return;
                                }
                            }
                        };
                        let parts = read_moment(&stored);
                        let stored_time = if parts.time.is_empty() {
                            "00:00".to_string()
                        } else {
                            parts.time
                        };
                        unchanged_moment =
                            parts.day.as_deref() == Some(day.as_str()) && stored_time == time;
                        let moment = format!("{day}T{time}:00");
                        (Json::String(moment.clone()), moment)
                    }
                }
            }
            FieldKind::Choice => {
                let choice = values.choice.clone().filter(|choice| !choice.is_empty());
                if required && choice.is_none() {
                    self.show_edit_message("This needs a value.", cx);
                    return;
                }
                let new_json = match &choice {
                    Some(choice) => Json::String(choice.clone()),
                    None => Json::Null,
                };
                (new_json, choice.unwrap_or_default())
            }
            FieldKind::Link => {
                let choice = values.choice.clone().filter(|choice| !choice.is_empty());
                if required && choice.is_none() {
                    self.show_edit_message("This needs a value.", cx);
                    return;
                }
                match choice {
                    Some(key) => {
                        let json = values
                            .link_key
                            .clone()
                            .unwrap_or_else(|| Json::String(key.clone()));
                        let shown = values.link_label.clone().unwrap_or_else(|| key.clone());
                        (json, shown)
                    }
                    None => (Json::Null, String::new()),
                }
            }
            _ => {
                if required && values.text.trim().is_empty() {
                    self.show_edit_message("This needs a value.", cx);
                    return;
                }
                let new_json = if values.text.is_empty() {
                    cleared_text(&stored)
                } else {
                    Json::String(values.text.clone())
                };
                (new_json, values.text.clone())
            }
        };
        if unchanged_moment || value_equal(&stored, &new_json) {
            let focus_back = matches!(cause, CommitCause::Enter);
            self.finish_editing(focus_back, window, cx);
            self.start_pending(window, cx);
            return;
        }
        let Some(mut editing) = self.editing.take() else {
            return;
        };
        editing.phase = Phase::Saving;
        editing.message = None;
        editing.refocus = matches!(cause, CommitCause::Enter);
        let built = self.build_control(
            ControlRequest {
                id,
                spec: &editing.spec,
                values,
                shown: &editing.shown,
                phase: Phase::Saving,
            },
            window,
            cx,
        );
        editing.control = built.control;
        editing.subs = built.subs;
        editing.blurs = built.blurs;
        self.editing = Some(editing);
        cx.notify();
        self.send_change(
            SaveAsk {
                id,
                index,
                old_shown,
                new_shown,
                column,
                new_json,
            },
            window,
            cx,
        );
    }

    /// Sends one hand change that sets one column of the sheet's row.
    fn send_change(&mut self, ask: SaveAsk, window: &mut Window, cx: &mut Context<Self>) {
        let SaveAsk {
            id,
            index,
            old_shown,
            new_shown,
            column,
            new_json,
        } = ask;
        let Some(store) = self.store.clone() else {
            self.save_failed(id, window, cx);
            return;
        };
        let Some(at) = self.origin.clone() else {
            self.save_failed(id, window, cx);
            return;
        };
        let Some(row) = self.shown().and_then(|sheet| sheet.row.clone()) else {
            self.save_failed(id, window, cx);
            return;
        };
        let mut set = JsonMap::new();
        set.insert(column, new_json);
        let mut change = JsonMap::new();
        change.insert("op".to_string(), Json::String("update".to_string()));
        change.insert("table".to_string(), Json::String(row.table.clone()));
        change.insert("key".to_string(), row.key.clone());
        change.insert("set".to_string(), Json::Object(set));
        let change = Json::Object(change);
        let origin = Origin::Sheet { at };
        let kind = self
            .editing
            .as_ref()
            .filter(|editing| editing.id == id)
            .map(|editing| editing.spec.kind);
        tracing::info!(table = %row.table, "changing a value on a sheet by hand");
        let Some(task) = store.read(cx).change(origin, vec![change], cx) else {
            self.save_failed(id, window, cx);
            return;
        };
        let done = SaveDone {
            id,
            index,
            old_shown,
            new_shown,
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            if result.is_err() {
                tracing::warn!(kind = ?kind, "a hand change from a sheet did not answer");
            }
            this.update_in(cx, |this, window, cx| {
                this.save_done(done, result, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Takes the answer to a hand change sent from a field.
    fn save_done(
        &mut self,
        done: SaveDone,
        result: anyhow::Result<Changed>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let SaveDone {
            id,
            index,
            old_shown,
            new_shown,
        } = done;
        if !self
            .editing
            .as_ref()
            .is_some_and(|editing| editing.id == id && editing.phase == Phase::Saving)
        {
            return;
        }
        match result {
            Ok(Changed {
                done: true, change, ..
            }) => {
                let refocus = self.editing.take().is_some_and(|editing| editing.refocus);
                if new_shown != old_shown {
                    self.overrides.insert(
                        index,
                        ShownOverride {
                            old: old_shown,
                            new: new_shown,
                        },
                    );
                }
                cx.emit(SheetEvent::Told {
                    words: "Saved.".to_string(),
                    tone: ToastTone::Good,
                    undo: change,
                });
                cx.notify();
                if refocus && let Some(handles) = self.field_handles.get(index) {
                    window.focus(&handles.value, cx);
                }
                self.start_pending(window, cx);
            }
            Ok(Changed {
                done: false,
                refusal,
                ..
            }) => {
                let message = refusal.unwrap_or_else(|| {
                    "This could not be saved, and nothing was changed.".to_string()
                });
                self.enter_refusal(id, message, window, cx);
            }
            Err(_) => self.save_failed(id, window, cx),
        }
    }

    /// Keeps the field open with the person's value and says why it was refused.
    fn enter_refusal(
        &mut self,
        id: u64,
        message: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .editing
            .as_ref()
            .is_some_and(|editing| editing.id == id && editing.phase == Phase::Saving)
        {
            return;
        }
        self.pending_start = None;
        let Some(mut editing) = self.editing.take() else {
            return;
        };
        let mut values = ControlValues::from_control(&editing.control, cx);
        if editing.spec.kind == FieldKind::Link {
            values.link_key = values
                .choice
                .as_ref()
                .and_then(|key| editing.link_keys.get(key).cloned())
                .or_else(|| values.link_key.clone());
            values.link_label = values.choice.as_ref().map(|key| {
                editing
                    .link_labels
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| key.clone())
            });
        }
        editing.phase = Phase::Editing;
        editing.message = Some(message);
        let refocus = editing.refocus;
        let built = self.build_control(
            ControlRequest {
                id,
                spec: &editing.spec,
                values,
                shown: &editing.shown,
                phase: Phase::Editing,
            },
            window,
            cx,
        );
        editing.control = built.control;
        editing.subs = built.subs;
        editing.blurs = built.blurs;
        self.editing = Some(editing);
        cx.notify();
        if refocus {
            self.focus_editing(id, window, cx);
        }
    }

    /// Keeps the field open and says a change got no answer.
    fn save_failed(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.enter_refusal(
            id,
            "Blank could not save this. Nothing was changed.".to_string(),
            window,
            cx,
        );
    }

    /// The control being edited, drawn in the place its value stood.
    fn edit_value(&self, editing: &Editing, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        match &editing.control {
            Control::Text(input) => match editing.phase {
                Phase::Editing => {
                    let focused = input.focus_handle(cx).is_focused(window);
                    let mut box_ = div()
                        .key_context("SheetText")
                        .flex()
                        .items_center()
                        .w_full()
                        .h(px(CONTROL_HEIGHT))
                        .px(px(9.0))
                        .rounded(px(CORNER_CONTROL))
                        .border_1()
                        .border_color(if focused { colors.focus } else { colors.edge })
                        .bg(colors.field)
                        .overflow_hidden()
                        .text_body()
                        .text_color(colors.ink)
                        .child(input.clone());
                    if focused {
                        box_ = box_.shadow(vec![
                            BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
                        ]);
                    }
                    div()
                        .key_context("SheetEdit")
                        .w_full()
                        .child(box_)
                        .into_any_element()
                }
                Phase::Reading | Phase::Saving => {
                    let text = input.read(cx).text().to_string();
                    div()
                        .key_context("SheetEdit")
                        .w_full()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .w_full()
                                .h(px(CONTROL_HEIGHT))
                                .px(px(9.0))
                                .rounded(px(CORNER_CONTROL))
                                .border_1()
                                .border_color(colors.edge)
                                .bg(colors.field)
                                .overflow_hidden()
                                .text_body()
                                .text_color(colors.off)
                                .child(text),
                        )
                        .into_any_element()
                }
            },
            Control::LongText(input) => div()
                .flex()
                .items_center()
                .key_context("SheetEdit")
                .w_full()
                .child(div().w_full().child(input.clone()))
                .into_any_element(),
            Control::Number(input) => div()
                .flex()
                .items_center()
                .key_context("SheetEdit")
                .w_full()
                .child(div().w_full().child(input.clone()))
                .into_any_element(),
            Control::Date(picker) => div()
                .flex()
                .items_center()
                .key_context("SheetEdit")
                .w_full()
                .child(div().w_full().child(picker.clone()))
                .into_any_element(),
            Control::Moment { date, time } => {
                let time_box = match editing.phase {
                    Phase::Editing => {
                        let focused = time.focus_handle(cx).is_focused(window);
                        let mut box_ = div()
                            .key_context("SheetText")
                            .flex()
                            .items_center()
                            .w(px(96.0))
                            .h(px(CONTROL_HEIGHT))
                            .px(px(9.0))
                            .rounded(px(CORNER_CONTROL))
                            .border_1()
                            .border_color(if focused { colors.focus } else { colors.edge })
                            .bg(colors.field)
                            .overflow_hidden()
                            .text_body()
                            .text_color(colors.ink)
                            .child(time.clone());
                        if focused {
                            box_ = box_.shadow(vec![
                                BoxShadow::new(px(0.0), px(0.0), colors.halo)
                                    .spread_radius(px(3.0)),
                            ]);
                        }
                        box_
                    }
                    Phase::Reading | Phase::Saving => {
                        let text = time.read(cx).text().to_string();
                        div()
                            .flex()
                            .items_center()
                            .w(px(96.0))
                            .h(px(CONTROL_HEIGHT))
                            .px(px(9.0))
                            .rounded(px(CORNER_CONTROL))
                            .border_1()
                            .border_color(colors.edge)
                            .bg(colors.field)
                            .overflow_hidden()
                            .text_body()
                            .text_color(colors.off)
                            .child(text)
                    }
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .key_context("SheetEdit")
                    .w_full()
                    .child(div().flex_1().min_w_0().child(date.clone()))
                    .child(time_box)
                    .into_any_element()
            }
            Control::Choice(picker) | Control::Link(picker) => div()
                .flex()
                .items_center()
                .key_context("SheetEdit")
                .w_full()
                .child(div().w_full().child(picker.clone()))
                .into_any_element(),
        }
    }

    /// Asks the workspace for the options a link pick-list offers when it opens.
    fn link_picker_changed(&mut self, id: u64, picker: &Entity<PickList>, cx: &mut Context<Self>) {
        let mut ask = false;
        if let Some(editing) = self.editing.as_mut()
            && editing.id == id
            && editing.phase == Phase::Editing
        {
            let open = picker.read(cx).is_open();
            if open && !editing.link_open {
                editing.link_open = true;
                ask = true;
            } else if !open && editing.link_open {
                editing.link_open = false;
            }
        }
        if ask {
            self.ask_link_options(id, None, cx);
        }
    }

    /// Schedules the options call for the search line's new text, 200 ms after it settles.
    fn link_search_changed(&mut self, id: u64, cx: &mut Context<Self>) {
        if !self
            .editing
            .as_ref()
            .is_some_and(|editing| editing.id == id && editing.phase == Phase::Editing)
        {
            return;
        }
        if let Some(editing) = self.editing.as_mut() {
            let previous = editing.link_search_task.take();
            drop(previous);
            editing.link_search_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                this.update(cx, |this, cx| this.link_search_due(id, cx))
                    .ok();
            }));
        }
    }

    /// Asks for the options matching the search text once it has settled.
    fn link_search_due(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(text) = self
            .editing
            .as_ref()
            .filter(|editing| editing.id == id && editing.phase == Phase::Editing)
            .and_then(|editing| match &editing.control {
                Control::Link(picker) => {
                    let picker = picker.read(cx);
                    Some(picker.search_text(cx))
                }
                _ => None,
            })
        else {
            return;
        };
        let search = (!text.is_empty()).then_some(text);
        self.ask_link_options(id, search, cx);
    }

    /// Sends the options call for a link field and marks its pick-list as loading.
    fn ask_link_options(&mut self, id: u64, search: Option<String>, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let Some(at) = self.origin.clone() else {
            return;
        };
        let Some(table) = self
            .shown()
            .and_then(|sheet| sheet.row.as_ref().map(|row| row.table.clone()))
        else {
            return;
        };
        let Some((column, picker, seq)) = self
            .editing
            .as_mut()
            .filter(|editing| editing.id == id && editing.phase == Phase::Editing)
            .and_then(|editing| {
                editing.link_options_seq = editing.link_options_seq.wrapping_add(1);
                let seq = editing.link_options_seq;
                let column = editing.spec.column.clone();
                match &editing.control {
                    Control::Link(picker) => Some((column, picker.clone(), seq)),
                    _ => None,
                }
            })
        else {
            return;
        };
        picker.update(cx, |picker, cx| picker.set_loading(true, cx));
        let asked = store
            .read(cx)
            .options(Origin::Sheet { at }, table, column, search, 50, cx);
        let Some(task) = asked else {
            picker.update(cx, |picker, cx| picker.set_loading(false, cx));
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            if result.is_err() {
                tracing::warn!("the options of a link field did not answer");
            }
            this.update(cx, |this, cx| this.link_options_done(id, seq, result, cx))
                .ok();
        })
        .detach();
    }

    /// Puts the link options the workspace gave into the open pick-list.
    fn link_options_done(
        &mut self,
        id: u64,
        seq: u64,
        result: anyhow::Result<Options>,
        cx: &mut Context<Self>,
    ) {
        if !self.editing.as_ref().is_some_and(|editing| {
            editing.id == id && editing.phase == Phase::Editing && editing.link_options_seq == seq
        }) {
            return;
        }
        match result {
            Ok(Options { options, more: _ }) => {
                let mut choices = Vec::with_capacity(options.len());
                let mut keys = Vec::with_capacity(options.len());
                let mut labels = Vec::with_capacity(options.len());
                for option in options {
                    let key = key_text(&option.key);
                    keys.push((key.clone(), option.key));
                    labels.push((key.clone(), option.label.clone()));
                    choices.push(PickChoice::new(key, option.label));
                }
                let picker = if let Some(editing) = self.editing.as_mut() {
                    editing.link_keys.extend(keys);
                    editing.link_labels.extend(labels);
                    match &editing.control {
                        Control::Link(picker) => Some(picker.clone()),
                        _ => None,
                    }
                } else {
                    None
                };
                if let Some(picker) = picker {
                    picker.update(cx, |picker, cx| {
                        picker.set_choices(choices, cx);
                        picker.set_loading(false, cx);
                    });
                }
            }
            Err(_) => {
                let picker = self
                    .editing
                    .as_ref()
                    .and_then(|editing| match &editing.control {
                        Control::Link(picker) => Some(picker.clone()),
                        _ => None,
                    });
                if let Some(picker) = picker {
                    picker.update(cx, |picker, cx| picker.set_loading(false, cx));
                }
            }
        }
    }

    /// Enter on an editable field starts editing it; on its quiet word, opens what the
    /// word names.
    fn edit_field_action(
        &mut self,
        _: &EditSheetField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(focused) = window.focused(cx) else {
            return;
        };
        let mut start = None;
        let mut opened = None;
        let mut address = None;
        if let Some(sheet) = self.shown() {
            for (index, handles) in self.field_handles.iter().enumerate() {
                if handles.value == focused {
                    start = Some(index);
                    break;
                }
                if handles.action == focused {
                    if let Some(field) = sheet.fields.get(index) {
                        if field.opens.is_some() {
                            opened = field.opens.clone();
                        } else if let Some(kind) = field.edit.as_ref().map(|spec| spec.kind)
                            && matches!(kind, FieldKind::Email | FieldKind::Phone | FieldKind::Web)
                            && !field.value.is_empty()
                        {
                            address = Some((kind, field.value.clone()));
                        }
                    }
                    break;
                }
            }
        }
        if let Some(index) = start {
            self.begin_edit(index, window, cx);
        } else if let Some(at) = opened {
            cx.emit(SheetEvent::Opened(at));
        } else if let Some((kind, value)) = address {
            cx.emit(SheetEvent::OpenAddress { kind, value });
        }
    }

    fn save_file_value(&mut self, change: FileChange, cx: &mut Context<Self>) {
        let index = change.index;
        let Some(store) = self.store.clone() else {
            return self.file_failed(index, "Blank could not save this. Nothing was changed.", cx);
        };
        let mut set = JsonMap::new();
        set.insert(
            change.column.clone(),
            Json::String(change.new_value.clone()),
        );
        let mut update = JsonMap::new();
        update.insert("op".to_string(), Json::String("update".to_string()));
        update.insert("table".to_string(), Json::String(change.row.table.clone()));
        update.insert("key".to_string(), change.row.key.clone());
        update.insert("set".to_string(), Json::Object(set));
        let update = Json::Object(update);
        tracing::info!(table = %change.row.table, "changing a file on a sheet by hand");
        let Some(task) = store.read(cx).change(
            Origin::Sheet {
                at: change.at.clone(),
            },
            vec![update],
            cx,
        ) else {
            return self.file_failed(index, "Blank could not save this. Nothing was changed.", cx);
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| this.file_saved(&change, result, cx))
                .ok();
        })
        .detach();
    }

    fn file_saved(
        &mut self,
        change: &FileChange,
        result: anyhow::Result<Changed>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Changed {
                done: true,
                change: undo,
                ..
            }) => {
                if change.new_value != change.old_value {
                    self.overrides.insert(
                        change.index,
                        ShownOverride {
                            old: change.old_value.clone(),
                            new: change.new_value.clone(),
                        },
                    );
                }
                let on_cloud = self
                    .store
                    .as_ref()
                    .is_some_and(|store| store.read(cx).is_on_cloud());
                if let Some(state) = self.files.get_mut(&change.index) {
                    state.adding = false;
                    state.adding_name = None;
                    state.missing = !on_cloud
                        && !change.new_value.is_empty()
                        && crate::file_field::is_missing(&change.new_value);
                }
                cx.emit(SheetEvent::Told {
                    words: "Saved.".to_string(),
                    tone: ToastTone::Good,
                    undo,
                });
                cx.notify();
            }
            Ok(Changed {
                refusal: Some(words),
                ..
            }) if !words.trim().is_empty() => self.file_failed(change.index, &words, cx),
            _ => self.file_failed(
                change.index,
                "Blank could not save this. Nothing was changed.",
                cx,
            ),
        }
    }

    fn file_failed(&mut self, index: usize, words: &str, cx: &mut Context<Self>) {
        if let Some(state) = self.files.get_mut(&index) {
            state.adding = false;
            state.adding_name = None;
        }
        cx.emit(SheetEvent::Told {
            words: words.to_string(),
            tone: ToastTone::Bad,
            undo: None,
        });
        cx.notify();
    }

    fn pick_file_for(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.files.get(&index).is_some_and(|state| state.adding) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let asked = cx.update(|cx| {
                cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: None,
                })
            });
            if let Ok(Ok(Some(paths))) = asked.await
                && let Some(path) = paths.into_iter().next()
            {
                this.update(cx, |this, cx| this.start_file_copy(index, path, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn start_file_copy(&mut self, index: usize, source: PathBuf, cx: &mut Context<Self>) {
        if self.files.get(&index).is_some_and(|state| state.adding) {
            return;
        }
        let change = (|| {
            let sheet = self.shown()?;
            let field = sheet.fields.get(index)?;
            Some(FileChange {
                index,
                old_value: field.value.clone(),
                new_value: String::new(),
                column: field.edit.as_ref()?.column.clone(),
                row: sheet.row.clone()?,
                at: self.origin.clone()?,
            })
        })();
        let on_cloud = self
            .store
            .as_ref()
            .is_some_and(|store| store.read(cx).is_on_cloud());
        if on_cloud {
            let Some(change) = change else {
                return self.file_failed(index, "Blank could not add this file.", cx);
            };
            let Some(name) = source
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_string)
            else {
                if let Some(state) = self.files.get_mut(&index) {
                    state.adding = false;
                    state.adding_name = None;
                }
                self.field_errors.insert(
                    index,
                    "Blank can't store a file with this name. Rename it, then try again."
                        .to_string(),
                );
                cx.notify();
                return;
            };
            if let Some(state) = self.files.get_mut(&index) {
                state.adding = true;
                state.adding_name = Some(name.clone());
            }
            self.field_errors.remove(&index);
            cx.notify();
            let send_name = name.clone();
            let upload = cx.background_spawn(async move {
                crate::cloud_file::upload_new(source, send_name).await
            });
            cx.spawn(async move |this, cx| {
                let result = upload.await;
                this.update(cx, move |this, cx| match result {
                    Ok(stored) => {
                        let mut change = change;
                        change.new_value = stored;
                        this.save_file_value(change, cx);
                    }
                    Err(error) => this.cloud_add_failed(index, &error, cx),
                })
                .ok();
            })
            .detach();
            return;
        }
        let (Some(mut change), Some(workspace)) = (change, crate::store::state_folder()) else {
            return self.file_failed(index, "Blank could not add this file.", cx);
        };
        if let Some(state) = self.files.get_mut(&index) {
            state.adding = true;
            state.adding_name = None;
        }
        self.field_errors.remove(&index);
        cx.notify();
        let copy =
            cx.background_spawn(
                async move { crate::file_field::copy_into_files(&workspace, &source) },
            );
        cx.spawn(async move |this, cx| {
            let result = copy.await;
            this.update(cx, move |this, cx| match result {
                Ok(stored) => {
                    change.new_value = stored;
                    this.save_file_value(change, cx);
                }
                Err(_) => this.file_failed(index, "Blank could not add this file.", cx),
            })
            .ok();
        })
        .detach();
    }

    /// Says under a file field why adding a file to Cloud failed.
    fn cloud_add_failed(
        &mut self,
        index: usize,
        error: &blank_client::web::WebError,
        cx: &mut Context<Self>,
    ) {
        use blank_client::web::WebError;
        let words = match error {
            WebError::Full | WebError::Refused { status: 507, .. } => {
                "There isn't enough room on the server for this file."
            }
            WebError::Refused { status: 422, .. } => {
                "Blank can't store a file with this name. Rename it, then try again."
            }
            _ => "Blank could not add this file. Check your internet connection and try again.",
        };
        if let Some(state) = self.files.get_mut(&index) {
            state.adding = false;
            state.adding_name = None;
        }
        self.field_errors.insert(index, words.to_string());
        cx.notify();
    }

    fn remove_file_field(&mut self, index: usize, cx: &mut Context<Self>) {
        let change = (|| {
            let sheet = self.shown()?;
            let field = sheet.fields.get(index)?;
            if field.value.is_empty() {
                return None;
            }
            Some(FileChange {
                index,
                old_value: field.value.clone(),
                new_value: String::new(),
                column: field.edit.as_ref()?.column.clone(),
                row: sheet.row.clone()?,
                at: self.origin.clone()?,
            })
        })();
        if let Some(change) = change {
            self.save_file_value(change, cx);
        }
    }

    /// Opens the file of a file field with the system's program.
    fn open_file_field(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(value) = self
            .shown()
            .and_then(|sheet| sheet.fields.get(index))
            .map(|field| field.value.clone())
        else {
            return;
        };
        let on_cloud = self
            .store
            .as_ref()
            .is_some_and(|store| store.read(cx).is_on_cloud());
        if on_cloud {
            if !value.is_empty()
                && let Some(at) = self.origin.clone()
            {
                cx.emit(SheetEvent::OpenRowFile { at, value });
            }
            return;
        }
        match crate::file_field::path_for(&value) {
            Some(path) if path.is_file() => cx.emit(SheetEvent::OpenFile { path }),
            _ if !value.is_empty() => {
                if let Some(state) = self.files.get_mut(&index) {
                    state.missing = true;
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// Says under the open control why the value cannot be saved and keeps it open.
    fn show_edit_message(&mut self, message: &str, cx: &mut Context<Self>) {
        self.pending_start = None;
        if let Some(editing) = self.editing.as_mut() {
            editing.message = Some(message.to_string());
        }
        cx.notify();
    }

    /// Gives up editing the field with `id`, putting the keyboard back on the field.
    fn cancel_editing_by_id(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .editing
            .as_ref()
            .is_some_and(|editing| editing.id == id && editing.phase == Phase::Editing)
        {
            self.pending_start = None;
            self.finish_editing(true, window, cx);
        }
    }

    /// Esc while editing gives up the edit and puts back what was there.
    fn cancel_edit_action(
        &mut self,
        _: &CancelSheetEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self
            .editing
            .as_ref()
            .filter(|editing| editing.phase == Phase::Editing)
            .map(|editing| editing.id)
        {
            self.cancel_editing_by_id(id, window, cx);
        }
    }

    /// Tab inside the one-line field leaves the control and moves to the next tab stop.
    fn sheet_tab_next(&mut self, _: &SheetTabNext, window: &mut Window, cx: &mut Context<Self>) {
        window.focus_next(cx);
    }

    /// Shift+Tab inside the one-line field moves to the previous tab stop.
    fn sheet_tab_prev(&mut self, _: &SheetTabPrev, window: &mut Window, cx: &mut Context<Self>) {
        window.focus_prev(cx);
    }
}

/// The captured words with the phrases Blank picked out underlined.
fn captured_words(pieces: &[QuotePiece], colors: ThemeColors) -> StyledText {
    let mut text = String::new();
    let mut highlights = Vec::new();
    for piece in pieces {
        let start = text.len();
        text.push_str(&piece.text);
        if piece.marked {
            highlights.push((
                start..text.len(),
                HighlightStyle {
                    underline: Some(UnderlineStyle {
                        thickness: px(1.0),
                        color: Some(colors.wait_line),
                        wavy: false,
                    }),
                    ..Default::default()
                },
            ));
        }
    }
    StyledText::new(text).with_highlights(highlights)
}

/// A small section title in the sheet's side column or under the record.
fn section_title(words: &str, count: Option<usize>, colors: ThemeColors) -> Div {
    let mut row = div()
        .flex()
        .items_baseline()
        .gap(px(6.0))
        .pb(px(6.0))
        .child(
            div()
                .text_meta()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.soft)
                .child(words.to_string()),
        );
    if let Some(count) = count {
        row = row.child(
            div()
                .text_meta()
                .text_color(colors.soft)
                .child(count.to_string()),
        );
    }
    row
}

impl SheetView {
    /// The captured words as a list of entries, each under its day.
    fn memory_entries(&self, sheet: &Sheet, colors: ThemeColors) -> Div {
        let mut list = div().flex().flex_col();
        let last = sheet.memory.len().saturating_sub(1);
        for (index, memory) in sheet.memory.iter().enumerate() {
            let mut row = div()
                .flex()
                .items_start()
                .gap(px(10.0))
                .py(px(9.0))
                .pb(px(10.0))
                .child(
                    div()
                        .flex_none()
                        .min_w(px(44.0))
                        .whitespace_nowrap()
                        .text_body()
                        .text_color(colors.soft)
                        .child(memory.day.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_name()
                                .text_color(colors.ink)
                                .child(memory.source.clone()),
                        )
                        .child(
                            div()
                                .text_body()
                                .text_color(colors.soft)
                                .child(captured_words(&memory.quote, colors)),
                        ),
                );
            if index < last {
                row = row.border_b_1().border_color(colors.line);
            }
            list = list.child(row);
        }
        list
    }
}

impl SheetView {
    /// A small word button inside a sheet field, such as `Open` or `Remove`.
    fn file_word(
        id: (&'static str, usize),
        label: &'static str,
        colors: ThemeColors,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        div()
            .id(id)
            .flex_none()
            .px(px(4.0))
            .py(px(1.0))
            .my(px(-2.0))
            .rounded(px(CORNER_SMALL))
            .cursor_pointer()
            .text_meta()
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.soft)
            .hover(move |style| style.bg(colors.fill).text_color(colors.ink))
            .on_click(on_click)
            .child(label)
            .into_any_element()
    }

    /// One labelled field with its value, its open editor or its tick box.
    fn field_cell(
        &self,
        index: usize,
        field: &SheetField,
        line_group: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = cx.theme().colors;
        let mut value_col = div().flex().flex_col().flex_1().min_w_0();
        if let Some(editing) = self
            .editing
            .as_ref()
            .filter(|editing| editing.index == index)
        {
            let control = self.edit_value(editing, window, cx);
            let mut control_row = div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .min_h(px(CONTROL_HEIGHT))
                .min_w_0()
                .w_full();
            if editing.phase == Phase::Saving {
                control_row = control_row
                    .child(div().flex_1().min_w_0().child(control))
                    .child(
                        div()
                            .flex_none()
                            .text_meta()
                            .text_color(colors.soft)
                            .child("Saving"),
                    );
            } else {
                control_row = control_row.child(control);
            }
            value_col = value_col.child(control_row);
            if let Some(message) = &editing.message {
                value_col = value_col.child(
                    div()
                        .mt(px(2.0))
                        .text_meta()
                        .text_color(colors.bad)
                        .child(message.clone()),
                );
            }
        } else if field
            .edit
            .as_ref()
            .is_some_and(|spec| spec.kind == FieldKind::Flag)
        {
            if let Some(flag) = self.flags.get(&index) {
                let ticked = flag.tick.read(cx).is_ticked();
                let color = if flag.busy { colors.off } else { colors.ink };
                let mut row = div().flex().items_center().min_w_0().child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(flag.tick.clone())
                        .child(div().text_body().text_color(color).child(if ticked {
                            "Yes"
                        } else {
                            "No"
                        })),
                );
                if flag.busy {
                    row = row.child(
                        div()
                            .ml(px(8.0))
                            .text_meta()
                            .text_color(colors.soft)
                            .child("Saving"),
                    );
                }
                value_col = value_col.child(row);
                if let Some(message) = &flag.message {
                    value_col = value_col.child(
                        div()
                            .mt(px(2.0))
                            .text_meta()
                            .text_color(colors.bad)
                            .child(message.clone()),
                    );
                }
            }
        } else if field
            .edit
            .as_ref()
            .is_some_and(|spec| spec.kind == FieldKind::File)
        {
            let adding = self.files.get(&index).is_some_and(|state| state.adding);
            let missing = self.files.get(&index).is_some_and(|state| state.missing);
            let name = crate::file_field::file_name(&field.value);
            let has_file = !name.is_empty();
            let mut row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .min_w_0()
                .min_h(px(18.0));
            if has_file {
                row = row.child(
                    div()
                        .flex_grow_1()
                        .min_w_0()
                        .truncate()
                        .text_body()
                        .text_color(colors.ink)
                        .child(name),
                );
            }
            if adding {
                let adding_name = self
                    .files
                    .get(&index)
                    .and_then(|state| state.adding_name.clone());
                let words = match adding_name {
                    Some(name) => format!("Adding {name}."),
                    None => "Adding the file.".to_string(),
                };
                row = row.child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(WorkingRing::new(WorkingRingSize::Small))
                        .child(div().text_meta().text_color(colors.soft).child(words)),
                );
            } else if !has_file {
                row = row.child(Self::file_word(
                    ("sheet-file-add", index),
                    "Add file",
                    colors,
                    cx.listener(move |this, _, _, cx| this.pick_file_for(index, cx)),
                ));
            } else {
                let mut actions = div().flex().flex_none().items_center().gap(px(8.0));
                if missing {
                    actions = actions.child(
                        div()
                            .flex_none()
                            .text_meta()
                            .text_color(colors.soft)
                            .child("This file is missing."),
                    );
                } else {
                    actions = actions.child(Self::file_word(
                        ("sheet-file-open", index),
                        "Open",
                        colors,
                        cx.listener(move |this, _, _, cx| this.open_file_field(index, cx)),
                    ));
                }
                actions = actions
                    .child(Self::file_word(
                        ("sheet-file-replace", index),
                        "Replace",
                        colors,
                        cx.listener(move |this, _, _, cx| this.pick_file_for(index, cx)),
                    ))
                    .child(Self::file_word(
                        ("sheet-file-remove", index),
                        "Remove",
                        colors,
                        cx.listener(move |this, _, _, cx| this.remove_file_field(index, cx)),
                    ));
                row = row.child(actions);
            }
            value_col = value_col.child(row);
        } else {
            let mut value_row = div().flex().items_center().min_w_0();
            if field.edit.is_some() {
                let handles = &self.field_handles[index];
                let focused = handles.value.is_focused(window);
                let empty = field.value.is_empty();
                let text = if empty {
                    "Add".to_string()
                } else {
                    field.value.clone()
                };
                let value = div()
                    .id(("sheet-field", index))
                    .key_context("SheetField")
                    .track_focus(&handles.value)
                    .cursor_pointer()
                    .min_w_0()
                    .ml(px(-4.0))
                    .px(px(4.0))
                    .py(px(1.0))
                    .my(px(-2.0))
                    .rounded(px(CORNER_SMALL))
                    .border_1()
                    .border_color(if focused {
                        colors.focus
                    } else {
                        transparent_black()
                    })
                    .text_body()
                    .text_color(if empty { colors.hint } else { colors.ink })
                    .when(focused, move |this| {
                        this.bg(colors.hover).shadow(vec![
                            BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
                        ])
                    })
                    .when(!focused, move |this| {
                        this.hover(move |style| style.bg(colors.hover))
                    })
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.begin_edit(index, window, cx)),
                    )
                    .child(text);
                value_row = value_row.child(value);

                let quiet = if let Some(opens) = field.opens.clone() {
                    Some(("Open", Some(opens)))
                } else {
                    match field.edit.as_ref().map(|spec| spec.kind) {
                        Some(FieldKind::Email) if !empty => Some(("Write", None)),
                        Some(FieldKind::Phone) if !empty => Some(("Call", None)),
                        Some(FieldKind::Web) if !empty => Some(("Open", None)),
                        _ => None,
                    }
                };
                if let Some((word, opens)) = quiet {
                    let action_focused = handles.action.is_focused(window);
                    let field_focused = handles.value.is_focused(window);
                    let mut word_element = div()
                        .id(("sheet-field-word", index))
                        .key_context("SheetField")
                        .track_focus(&handles.action)
                        .flex_none()
                        .ml(px(8.0))
                        .px(px(4.0))
                        .py(px(1.0))
                        .my(px(-2.0))
                        .rounded(px(CORNER_SMALL))
                        .cursor_pointer()
                        .text_meta()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if action_focused || field_focused {
                            colors.ink
                        } else {
                            colors.soft.opacity(0.0)
                        })
                        .group_hover(line_group.clone(), move |style| {
                            style.text_color(colors.ink)
                        })
                        .hover(move |style| style.bg(colors.fill))
                        .child(word);
                    if let Some(opens) = opens {
                        word_element = word_element.on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(SheetEvent::Opened(opens.clone()))
                        }));
                    } else if let Some(kind) = field.edit.as_ref().map(|spec| spec.kind) {
                        let value = field.value.clone();
                        word_element = word_element.on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(SheetEvent::OpenAddress {
                                kind,
                                value: value.clone(),
                            })
                        }));
                    }
                    value_row = value_row.child(word_element);
                }
            } else {
                let mut value = div()
                    .id(("sheet-field", index))
                    .min_w_0()
                    .text_body()
                    .text_color(colors.ink)
                    .child(field.value.clone());
                if let Some(opens) = field.opens.clone() {
                    value = value
                        .cursor_pointer()
                        .ml(px(-4.0))
                        .px(px(4.0))
                        .py(px(1.0))
                        .my(px(-2.0))
                        .rounded(px(CORNER_SMALL))
                        .text_strong()
                        .hover(move |style| style.bg(colors.fill))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(SheetEvent::Opened(opens.clone()))
                        }));
                }
                value_row = value_row.child(value);
            }
            value_col = value_col.child(value_row);
        }
        if let Some(message) = self.field_errors.get(&index) {
            value_col = value_col.child(
                div()
                    .mt(px(2.0))
                    .text_meta()
                    .text_color(colors.bad)
                    .child(message.clone()),
            );
        }
        let mut cell = div()
            .flex()
            .items_start()
            .gap(px(18.0))
            .min_w_0()
            .child(
                div()
                    .flex_none()
                    .w(px(104.0))
                    .text_body()
                    .text_color(colors.soft)
                    .child(field.label.clone()),
            )
            .child(value_col);
        if field
            .edit
            .as_ref()
            .is_some_and(|spec| spec.kind == FieldKind::File)
        {
            cell = cell.on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                if let Some(path) = paths.paths().first() {
                    this.start_file_copy(index, path.clone(), cx);
                }
            }));
        }
        cell
    }

    /// Rows of fields at the default even shares, `columns` to a row.
    fn default_field_rows(
        &self,
        sheet: &Sheet,
        indices: &[usize],
        columns: usize,
        line_seq: &mut usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut container = div().flex().flex_col().gap(px(6.0)).w_full();
        let columns = columns.max(1);
        for chunk in indices.chunks(columns) {
            let line_index = *line_seq;
            *line_seq += 1;
            let line_group: SharedString = format!("sheet-field-line-{}", line_index).into();
            let mut field_line = div()
                .id(("sheet-field-line", line_index))
                .group(line_group.clone())
                .flex()
                .items_start()
                .gap(px(18.0))
                .w_full();
            for &index in chunk {
                let cell = self
                    .field_cell(index, &sheet.fields[index], line_group.clone(), window, cx)
                    .flex_1();
                field_line = field_line.child(cell);
            }
            if chunk.len() < columns {
                field_line = field_line.child(div().flex_1().min_w_0());
            }
            container = container.child(field_line);
        }
        container
    }

    /// One group of linked rows under its heading, with its add footer.
    fn group_part(
        &self,
        group_index: usize,
        group: &SheetGroup,
        top_padding: bool,
        colors: ThemeColors,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut part = div().flex().flex_col().flex_none().min_w_0();
        let heading = div()
            .flex()
            .items_baseline()
            .gap(px(6.0))
            .when(top_padding, |this| this.pt(px(18.0)))
            .pb(px(2.0))
            .child(
                div()
                    .text_meta()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.soft)
                    .child(group.name.clone()),
            )
            .child(
                div()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(group.rows.len().to_string()),
            );
        part = part.child(heading);
        let mut seen: HashMap<u64, usize> = HashMap::new();
        let mut rows = div().flex().flex_col().flex_none().min_w_0();
        for row in &group.rows {
            let base = crate::sheet_group_add::group_row_identity(&group.name, row);
            let occurrence = seen.entry(base).or_insert(0usize);
            let key = crate::sheet_group_add::group_row_key(&group.name, row, *occurrence);
            *occurrence += 1;
            let mut line = div()
                .id(("sheet-row-key", key))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(14.0))
                .h(px(31.0))
                .border_b_1()
                .border_color(colors.line)
                .text_body()
                .text_color(colors.ink);
            if let Some(opens) = row.opens.clone() {
                line = line
                    .cursor_pointer()
                    .hover(move |style| style.bg(colors.hover))
                    .on_click(
                        cx.listener(move |_, _, _, cx| cx.emit(SheetEvent::Opened(opens.clone()))),
                    );
            }
            let line = line
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .flex_grow(1.1)
                        .flex_shrink(1.0)
                        .flex_basis(relative(0.0))
                        .text_name()
                        .text_color(colors.ink)
                        .child(row.name.clone()),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .flex_grow(1.0)
                        .flex_shrink(1.0)
                        .flex_basis(relative(0.0))
                        .text_color(colors.soft)
                        .child(row.detail.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(72.0))
                        .text_right()
                        .whitespace_nowrap()
                        .text_color(colors.ink)
                        .child(row.amount.clone()),
                );
            let content: AnyElement = if self.group_add.motion.entering.contains_key(&key) {
                let lit = motion::Lit::new(("sheet-row-lit", key), colors.wait_fill, line);
                motion::Appear::new(("sheet-row-appear", key), div().child(lit))
                    .duration(motion::QUICK)
                    .into_any_element()
            } else {
                line.into_any_element()
            };
            rows = rows.child(
                self.group_add.motion.spaces[group_index]
                    .glide(("sheet-row-glide", key), content)
                    .ground(colors.bg)
                    .skip(self.group_snap.get()),
            );
        }
        part = part
            .child(self.group_add.motion.spaces[group_index].frame(point(px(0.0), px(0.0)), rows));
        if group.add.is_some()
            && let Some(footer) = self.group_add.render_footer(group_index, cx)
        {
            part = part.child(footer);
        }
        part
    }

    /// The record's body drawn in the rows its layout gives.
    fn render_layout(
        &self,
        sheet: &Sheet,
        wide: bool,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = cx.theme().colors;
        let Some(layout) = &sheet.layout else {
            return div();
        };
        let reserved: Vec<String> = layout
            .rows
            .iter()
            .flatten()
            .filter(|part| part.is_fields())
            .flat_map(|part| part.rows.iter().flatten())
            .map(|place| place.label.clone())
            .collect();
        let plain_fields_block = layout
            .rows
            .iter()
            .flatten()
            .any(|part| part.is_fields() && part.rows.is_empty());
        let columns = if wide && width >= 1100.0 { 2 } else { 1 };
        let mut used = vec![false; sheet.fields.len()];
        let mut seen_groups: Vec<String> = Vec::new();
        let mut seen_actions = false;
        let mut seen_emails = false;
        let mut seen_whatsapp = false;
        let mut seen_history = false;
        let mut seen_memory = false;
        let mut first_fields_block = true;
        let mut line_seq = 0usize;
        let mut arranged = div().flex().flex_col().gap(px(12.0)).pt(px(16.0)).w_full();
        for row in &layout.rows {
            let mut row_div = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_start()
                .gap(px(12.0))
                .w_full();
            let mut shown = 0usize;
            for part in row {
                let built: Option<Div> = match part.kind_name() {
                    "fields" => {
                        let mut content = div().flex().flex_col().gap(px(6.0)).w_full();
                        let mut any = false;
                        if part.rows.is_empty() {
                            let indices: Vec<usize> = sheet
                                .fields
                                .iter()
                                .enumerate()
                                .filter(|(index, _)| !used[*index])
                                .map(|(index, _)| index)
                                .collect();
                            if !indices.is_empty() {
                                for &index in &indices {
                                    used[index] = true;
                                }
                                let rows = self.default_field_rows(
                                    sheet,
                                    &indices,
                                    columns,
                                    &mut line_seq,
                                    window,
                                    cx,
                                );
                                content = content.child(rows);
                                any = true;
                            }
                        } else {
                            for field_row in &part.rows {
                                let line_index = line_seq;
                                let line_group: SharedString =
                                    format!("sheet-field-line-{}", line_index).into();
                                let mut field_line = div()
                                    .id(("sheet-field-line", line_index))
                                    .group(line_group.clone())
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_start()
                                    .gap(px(18.0))
                                    .w_full();
                                let mut count = 0usize;
                                for place in field_row {
                                    let found = sheet
                                        .fields
                                        .iter()
                                        .enumerate()
                                        .find(|(index, field)| {
                                            !used[*index] && field.label == place.label
                                        })
                                        .map(|(index, _)| index);
                                    let Some(index) = found else {
                                        continue;
                                    };
                                    used[index] = true;
                                    let mut cell = self.field_cell(
                                        index,
                                        &sheet.fields[index],
                                        line_group.clone(),
                                        window,
                                        cx,
                                    );
                                    if let Some(fixed) = place.width {
                                        cell = cell.flex_none().w(px(fixed.value()));
                                    } else {
                                        let grow =
                                            place.grow.map(|span| span.value()).unwrap_or(1.0);
                                        cell = cell
                                            .flex_grow(grow)
                                            .flex_shrink(1.0)
                                            .flex_basis(relative(0.0));
                                    }
                                    field_line = field_line.child(cell);
                                    count += 1;
                                }
                                if count > 0 {
                                    line_seq += 1;
                                    content = content.child(field_line);
                                    any = true;
                                }
                            }
                            if first_fields_block && !plain_fields_block {
                                let indices: Vec<usize> = sheet
                                    .fields
                                    .iter()
                                    .enumerate()
                                    .filter(|(index, field)| {
                                        !used[*index]
                                            && !reserved.iter().any(|label| label == &field.label)
                                    })
                                    .map(|(index, _)| index)
                                    .collect();
                                if !indices.is_empty() {
                                    for &index in &indices {
                                        used[index] = true;
                                    }
                                    let rows = self.default_field_rows(
                                        sheet,
                                        &indices,
                                        columns,
                                        &mut line_seq,
                                        window,
                                        cx,
                                    );
                                    content = content.child(rows);
                                    any = true;
                                }
                            }
                        }
                        first_fields_block = false;
                        if any {
                            let mut block = div().flex().flex_col().min_w_0();
                            if let Some(name) = part.name.as_ref().filter(|name| !name.is_empty()) {
                                block = block.child(
                                    div()
                                        .text_meta()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(colors.soft)
                                        .pb(px(6.0))
                                        .child(name.clone()),
                                );
                            }
                            Some(block.child(content))
                        } else {
                            None
                        }
                    }
                    "group" => {
                        let name = part.name.clone().unwrap_or_default();
                        if seen_groups.iter().any(|seen| seen == &name) {
                            None
                        } else if let Some((group_index, group)) = sheet
                            .groups
                            .iter()
                            .enumerate()
                            .find(|(_, group)| group.name == name)
                        {
                            seen_groups.push(name);
                            Some(self.group_part(group_index, group, false, colors, cx))
                        } else {
                            None
                        }
                    }
                    "actions" => {
                        if seen_actions || sheet.actions.is_empty() {
                            None
                        } else {
                            seen_actions = true;
                            Some(div().child(self.actions.render_row(window, cx)))
                        }
                    }
                    "emails" => {
                        if seen_emails {
                            None
                        } else {
                            let part = self.emails_render(window, colors, false, cx);
                            if part.is_some() {
                                seen_emails = true;
                            }
                            part
                        }
                    }
                    "whatsapp" if !seen_whatsapp => {
                        let part = self.whatsapp_part(false, cx);
                        seen_whatsapp = part.is_some();
                        part
                    }
                    "history" => {
                        if seen_history {
                            None
                        } else {
                            let part = crate::history::aside(sheet, window, cx);
                            if part.is_some() {
                                seen_history = true;
                            }
                            part
                        }
                    }
                    "memory" => {
                        if seen_memory || sheet.memory.is_empty() {
                            None
                        } else {
                            seen_memory = true;
                            Some(
                                div()
                                    .flex()
                                    .flex_col()
                                    .w_full()
                                    .child(section_title(
                                        "Memory",
                                        Some(sheet.memory.len()),
                                        colors,
                                    ))
                                    .child(self.memory_entries(sheet, colors)),
                            )
                        }
                    }
                    _ => None,
                };
                if let Some(mut element) = built {
                    if part.kind_name() == "whatsapp" && !wide {
                        // A chat needs the whole width here, so the others go on a line of
                        // their own.
                        element = element.flex_none().w_full();
                    } else if let Some(fixed) = part.width {
                        element = element.flex_none().w(px(fixed.value()));
                    } else {
                        let grow = part.grow.map(|span| span.value()).unwrap_or(1.0);
                        element = element
                            .flex_grow(grow)
                            .flex_shrink(1.0)
                            .flex_basis(relative(0.0))
                            .min_w_0();
                    }
                    row_div = row_div.child(element);
                    shown += 1;
                }
            }
            if shown > 0 {
                arranged = arranged.child(row_div);
            }
        }
        arranged
    }

    /// The arranged record inside its scrolling body, with the frame above it.
    fn arranged_view(
        &self,
        sheet: &Sheet,
        wide: bool,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors;
        let mut column = div()
            .flex()
            .flex_col()
            .flex_none()
            .px(px(26.0))
            .pt(px(14.0))
            .pb(px(18.0));
        let back = BackLink::new("sheet-back", self.back.clone())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SheetEvent::Back)));
        column = column.child(div().mb(px(5.0)).child(back));
        let mut header = div().flex().flex_col().pb(px(12.0)).child(
            div()
                .min_w_0()
                .truncate()
                .text_title()
                .text_color(colors.ink)
                .child(sheet.title.clone()),
        );
        if !sheet.sub.is_empty() {
            header = header.child(
                div()
                    .text_body()
                    .text_color(colors.soft)
                    .child(sheet.sub.clone()),
            );
        }
        column = column.child(header);
        let actions_in_layout = sheet.layout.as_ref().is_some_and(|layout| {
            layout
                .rows
                .iter()
                .flatten()
                .any(|part| part.kind_name() == "actions")
        });
        if !sheet.actions.is_empty() && !actions_in_layout {
            column = column.child(self.actions.render_row(window, cx));
        }
        if let Some(form) = self.actions.open_form() {
            column = column.child(div().flex_none().pt(px(12.0)).child(form));
        }
        column = column.child(self.render_layout(sheet, wide, width, window, cx));
        div()
            .id("sheet-body")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(column)
    }
}

impl Render for SheetView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let motion_now = cx.background_executor().now();
        self.group_add.motion.prune(motion_now);
        self.group_snap.set(self.group_add.motion.snap);
        self.group_add.motion.snap = false;
        let width = self.room.width(window);
        let beside = self.from_list && width >= 1000.0;
        let wide = !beside && width >= 900.0;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs() as i64)
            .unwrap_or(0);
        let clock_key = self.emails.time_key(now);
        self.watch_clock(clock_key, cx);

        let back = BackLink::new("sheet-back", self.back.clone())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SheetEvent::Back)));

        let root = div()
            .id("sheet-root")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .size_full()
            .child(self.room.probe(cx.entity().downgrade()))
            .on_action(cx.listener(Self::edit_field_action))
            .on_action(cx.listener(Self::cancel_edit_action))
            .on_action(cx.listener(Self::sheet_tab_next))
            .on_action(cx.listener(Self::sheet_tab_prev));

        match &self.state {
            State::Reading => root.child(div().px(px(26.0)).pt(px(14.0)).child(back)),
            State::Missing => root.child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .px(px(26.0))
                    .pt(px(14.0))
                    .pb(px(18.0))
                    .child(div().mb(px(5.0)).child(back))
                    .child(
                        div()
                            .text_body()
                            .text_color(colors.soft)
                            .child("There is nothing to show here. It may have been removed."),
                    ),
            ),
            State::Failed(reason) => root.child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .px(px(26.0))
                    .pt(px(14.0))
                    .pb(px(18.0))
                    .child(div().mb(px(5.0)).child(back))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_none()
                                    .mt(px(3.0))
                                    .child(Mark::new(MarkKind::Fail)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .child(div().text_body().text_color(colors.bad).child(
                                        "Blank could not read this sheet. Nothing was changed.",
                                    ))
                                    .child(
                                        div()
                                            .mt(px(2.0))
                                            .text_meta()
                                            .text_color(colors.soft)
                                            .child(reason.clone()),
                                    ),
                            ),
                    ),
            ),
            State::Shown(sheet) => {
                let sheet = sheet.as_ref().clone();
                if sheet.layout.is_some() {
                    return root.child(self.arranged_view(&sheet, wide, width, window, cx));
                }
                let sheet = &sheet;
                let mut main = div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .px(px(26.0))
                    .pt(px(14.0))
                    .pb(px(18.0))
                    .child(div().mb(px(5.0)).child(back));

                let mut header = div().flex().flex_col().pb(px(12.0)).child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_title()
                        .text_color(colors.ink)
                        .child(sheet.title.clone()),
                );
                if !sheet.sub.is_empty() {
                    header = header.child(
                        div()
                            .text_body()
                            .text_color(colors.soft)
                            .child(sheet.sub.clone()),
                    );
                }
                main = main.child(header);

                if !sheet.actions.is_empty() {
                    main = main.child(self.actions.render_row(window, cx));
                }

                if let Some(form) = self.actions.open_form() {
                    main = main.child(div().flex_none().pt(px(12.0)).child(form));
                }

                if !sheet.fields.is_empty() {
                    let columns = if wide && width >= 1100.0 { 2 } else { 1 };
                    let mut block = div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .pt(px(16.0));
                    for (line_index, line) in sheet.fields.chunks(columns).enumerate() {
                        let line_group: SharedString =
                            format!("sheet-field-line-{}", line_index).into();
                        let mut field_line = div()
                            .id(("sheet-field-line", line_index))
                            .group(line_group.clone())
                            .flex()
                            .items_start()
                            .gap(px(18.0));
                        for (offset, field) in line.iter().enumerate() {
                            let index = line_index * columns + offset;
                            field_line = field_line.child(
                                self.field_cell(index, field, line_group.clone(), window, cx)
                                    .flex_1(),
                            );
                        }
                        if line.len() < columns {
                            field_line = field_line.child(div().flex_1().min_w_0());
                        }
                        block = block.child(field_line);
                    }
                    main = main.child(block);
                }

                for (group_index, group) in sheet.groups.iter().enumerate() {
                    main = main.child(self.group_part(group_index, group, true, colors, cx));
                }

                if let Some(emails) = self.emails_render(window, colors, true, cx) {
                    main = main.child(emails);
                }
                main = main.children(self.whatsapp_part(true, cx));

                if !wide {
                    let mut body = div()
                        .id("sheet-body")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .child(main);
                    body = crate::history::section(body, sheet, window, cx);
                    if !sheet.memory.is_empty() {
                        let entries = self.memory_entries(sheet, colors);
                        body = body.child(
                            div()
                                .flex_none()
                                .flex()
                                .flex_col()
                                .w_full()
                                .border_t_1()
                                .border_color(colors.line)
                                .px(px(26.0))
                                .pt(px(16.0))
                                .pb(px(12.0))
                                .child(section_title("Memory", Some(sheet.memory.len()), colors))
                                .child(entries),
                        );
                    }
                    root.child(body)
                } else {
                    let main_scroll = div()
                        .id("sheet-body")
                        .flex()
                        .flex_col()
                        .flex_grow(1.42)
                        .flex_shrink(1.0)
                        .flex_basis(relative(0.0))
                        .min_w_0()
                        .min_h_0()
                        .h_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .child(main);
                    let mut aside_inner = div().flex().flex_col().w_full();
                    let mut first = true;
                    if let Some(history) = crate::history::aside(sheet, window, cx) {
                        aside_inner = aside_inner.child(history);
                        first = false;
                    }
                    if !sheet.memory.is_empty() {
                        let entries = self.memory_entries(sheet, colors);
                        let mut memory = div()
                            .flex()
                            .flex_col()
                            .w_full()
                            .when(!first, |this| this.pt(px(18.0)));
                        memory = memory
                            .child(section_title("Memory", Some(sheet.memory.len()), colors))
                            .child(entries);
                        aside_inner = aside_inner.child(memory);
                    }
                    let aside_scroll = div()
                        .id("sheet-aside")
                        .flex()
                        .flex_col()
                        .flex_grow(1.0)
                        .flex_shrink(1.0)
                        .flex_basis(relative(0.0))
                        .min_w_0()
                        .min_h_0()
                        .h_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.aside_scroll)
                        .border_l_1()
                        .border_color(colors.line)
                        .px(px(22.0))
                        .pt(px(16.0))
                        .pb(px(16.0))
                        .child(aside_inner);
                    root.child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .child(main_scroll)
                            .child(aside_scroll),
                    )
                }
            }
        }
    }
}
