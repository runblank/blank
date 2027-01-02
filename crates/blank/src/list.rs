use std::{
    cell::{Cell as StateCell, RefCell},
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

#[path = "list_columns.rs"]
mod list_columns;
#[path = "list_pages.rs"]
mod list_pages;
#[path = "list_seek.rs"]
mod list_seek;
#[path = "list_timeline.rs"]
mod list_timeline;
#[path = "list_views.rs"]
mod list_views;

pub use list_pages::{PageMark, page_count, page_marks, page_of_row, page_words};

use blank_core::{
    ActionWhatsApp, Block, ColumnKind, ColumnRoom, FieldKind, FieldSpec, Filter, Json, JsonMap,
    ListColumn, ListLook, ListPage, Origin, SavedView, SheetRef, SortBy, ValueCount,
};
use blank_protocol::{Cell, ContextItem};
use blank_theme::ActiveTheme;
use blank_ui::motion;
use blank_ui::{
    Button, EmptyState, Mark, MarkKind, RowMenu, RowMenuEvent, RowMenuItem, Scrollbar, TextInput,
    TextInputEvent, TextStyles, TickBox, TickBoxEvent, ToastTone, icons, sizes,
};
use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, Div, Element, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, GlobalElementId, InspectorElementId, IntoElement, LayoutId,
    ListHorizontalSizingBehavior, MouseExitEvent, MouseMoveEvent, Pixels, Point, Render,
    ScrollEvent, ScrollHandle, ScrollStrategy, Subscription, Task, UniformListScrollHandle,
    WeakEntity, Window, canvas, div, point, prelude::*, px, relative, svg, uniform_list,
};

use crate::{
    actions::{ListSearchDown, ListSearchEscape, OpenRow},
    list_choices::{FindBook, ListChoices, MatchingCell, matching_words},
    list_filters::{FilterBar, FilterBarEvent},
    list_form::{FormEvent, FormSlot, NewRowForm},
    list_select::{self, SelectionBar, SelectionEvent, SelectionTarget},
    list_tiles,
    room::Room,
    store::Store,
};

/// The room between two columns of a list, and between the last column and the `Columns`
/// action at the right end of the header line.
const COLUMN_GAP: f32 = 14.0;

/// The room the `Columns` action takes at the right end of the header line. Every row
/// leaves the same room empty there, so each name stands over its own values.
pub(super) const COLUMNS_ACTION_ROOM: f32 = 56.0;

/// The room the list keeps from the window's edges on both sides.
const PAGE_EDGE: f32 = 16.0;

/// The room inside a list's row, its column names and its filter line.
const ROW_PAD: f32 = 10.0;

/// The room between a list's content and the window's edge.
const ROW_EDGE: f32 = PAGE_EDGE + ROW_PAD;

/// The room a sideways table leaves at the right for the gap and the `Columns` action.
const COLUMNS_EDGE: f32 = ROW_EDGE + COLUMN_GAP + COLUMNS_ACTION_ROOM;

/// How long after the last change to a list's search text its rows are read again.
const SEARCH_DEBOUNCE: Duration = Duration::from_millis(250);

/// What a list tells the window besides a sheet or a toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListNotice {
    /// Something on the list was clicked and points to a place to open.
    Opened(blank_core::Open),
    /// What a person chose to find rows by changed, so the list is read again. The
    /// selection is cleared when `clear_selection` is true.
    FindChanged { clear_selection: bool },
    /// The person clicked the switch between the list and its board.
    ViewChanged,
    /// The person asked for another page of the list.
    PageChanged,
}

impl EventEmitter<ListNotice> for ListView {}

/// What a person did in a list. It has no `Debug`, so that words a person typed are never
/// printed by accident.
#[derive(Clone, PartialEq, Eq)]
pub enum ListEvent {
    /// Something that opens a sheet was clicked.
    Opened(SheetRef),
    /// Something changed or was refused; the window may show these words and take back `undo`.
    Told {
        words: String,
        tone: ToastTone,
        undo: Option<i64>,
    },
    /// The person arranged this list's columns. The window shows `words` with Undo, and
    /// Undo sends one more arrange with `before` for `list`.
    Arranged {
        list: String,
        words: String,
        before: ListLook,
    },
    /// The WhatsApp button of a row was clicked: open the chat or the template.
    WhatsApp(ActionWhatsApp),
    /// The add-column form asks the AI for a new column in these words.
    Asked { words: String },
}

impl EventEmitter<ListEvent> for ListView {}

/// The text a cell shows: flags as Yes or No, and everything else as it is.
pub(crate) fn shown_text(kind: ColumnKind, value: Option<&str>) -> String {
    match kind {
        ColumnKind::Flag => match value {
            Some("true") => "Yes".to_string(),
            Some("false") => "No".to_string(),
            Some(other) => other.to_string(),
            None => String::new(),
        },
        _ => value.unwrap_or_default().to_string(),
    }
}

/// The words of a row's WhatsApp button and whom it writes to, when the row has one.
fn whom_of(page: &ListPage, row_index: usize) -> Option<(String, ActionWhatsApp)> {
    let offered = page.whatsapp.as_ref()?;
    let whom = offered.rows.get(row_index)?.clone()?;
    Some((offered.label.clone(), whom))
}

/// A row's menu and the subscription to what is taken from it.
struct RowMenuEntry {
    menu: Entity<RowMenu>,
    _events: Subscription,
}

/// A row's tick box and the subscription to its changes.
struct TickBoxEntry {
    tick: Entity<TickBox>,
    _events: Subscription,
}

/// What a change sent from the list was for.
#[derive(Clone, Copy)]
enum ChangeOutcome {
    /// One row deleted from its menu.
    DeleteRow,
    /// Every ticked row deleted at once.
    DeleteSelection { count: usize },
    /// One column set to one value on every ticked row.
    SetSelection { count: usize },
    /// One card moved to another column of the list's board.
    MoveCard,
    /// One item moved to another day of the list's calendar.
    MoveItem,
}

impl ChangeOutcome {
    /// How many rows the change touches, for a log line.
    fn rows(self) -> usize {
        match self {
            Self::DeleteRow | Self::MoveCard | Self::MoveItem => 1,
            Self::DeleteSelection { count } | Self::SetSelection { count } => count,
        }
    }

    /// The words told when the change was done.
    fn done_words(self) -> String {
        match self {
            Self::DeleteRow => "Deleted.".to_string(),
            Self::DeleteSelection { count: 1 } => "Deleted 1 row.".to_string(),
            Self::DeleteSelection { count } => format!("Deleted {count} rows."),
            Self::SetSelection { .. } | Self::MoveCard | Self::MoveItem => "Saved.".to_string(),
        }
    }

    /// The words told when the change was refused.
    fn refused_words(self, refusal: Option<String>) -> String {
        refusal.unwrap_or_else(|| match self {
            Self::DeleteRow | Self::DeleteSelection { .. } => {
                "This could not be deleted, and nothing was changed.".to_string()
            }
            Self::SetSelection { .. } | Self::MoveCard | Self::MoveItem => {
                "This could not be saved, and nothing was changed.".to_string()
            }
        })
    }

    /// The words told when the call itself failed.
    fn failed_words(self) -> &'static str {
        match self {
            Self::DeleteRow | Self::DeleteSelection { .. } => {
                "Blank could not delete this. Nothing was changed."
            }
            Self::SetSelection { .. } | Self::MoveCard | Self::MoveItem => {
                "Blank could not save this. Nothing was changed."
            }
        }
    }
}

/// What the list's rows are doing in the shared glide space.
#[derive(Default)]
struct RowsMotion {
    /// The space rows glide in.
    space: motion::GlideSpace,
    /// Whether the rows shown now have stable keys to glide by.
    keyed: bool,
    /// Whether the next drawing puts every row straight at its place.
    snap: bool,
    /// Rows that just appeared, by key number, and when they did.
    entering: HashMap<u64, Instant>,
    /// Cells whose value changed, with a number for each change and when it happened.
    changed: HashMap<(u64, usize), (u64, Instant)>,
    /// Rows that changed place through a changed value, to draw above the others.
    on_top: HashMap<u64, Instant>,
    /// The number the next changed cell gets.
    next_change: u64,
    /// When rows may stop gliding, while the rows beyond the sight edge are drawn.
    gliding_until: Option<Instant>,
    /// Whether the next page read must still the rows.
    standing: bool,
}

impl RowsMotion {
    /// Forgets what rows were doing and stands the next page read still.
    fn stand(&mut self) {
        self.standing = true;
        self.entering.clear();
        self.changed.clear();
        self.on_top.clear();
        self.gliding_until = None;
    }

    /// Drops what is old enough to be finished.
    fn prune(&mut self, now: Instant) {
        let keep_lit = motion::LIT + Duration::from_millis(60);
        self.entering
            .retain(|_, at| now.saturating_duration_since(*at) < keep_lit);
        let keep_quick = motion::QUICK + Duration::from_millis(50);
        self.changed
            .retain(|_, (_, at)| now.saturating_duration_since(*at) < keep_quick);
        let keep_top = motion::GLIDE + Duration::from_millis(120);
        self.on_top
            .retain(|_, at| now.saturating_duration_since(*at) < keep_top);
        if self.gliding_until.is_some_and(|until| now >= until) {
            self.gliding_until = None;
        }
    }

    /// Whether rows just beyond the sight edge should be drawn while they glide.
    fn gliding(&self, now: Instant) -> bool {
        self.gliding_until.is_some_and(|until| now < until)
    }
}

/// How far each column's contents are drawn from the column's new place while the
/// columns make room or change order.
#[derive(Default)]
struct ColumnsMotion {
    /// Each column's sideways place, moving toward its new one.
    places: HashMap<String, motion::GlideValue>,
    /// How far each column's contents are drawn from where they are laid out.
    offsets: HashMap<String, f32>,
    /// The list width the places were last worked out for.
    width: f32,
    /// Whether the next drawing puts every column at its place at once.
    snap: bool,
}

impl ColumnsMotion {
    /// Forgets every column's place, so the next drawing starts where the columns stand.
    fn reset(&mut self) {
        self.places.clear();
        self.offsets.clear();
        self.width = 0.0;
        self.snap = true;
    }

    /// How far the contents of `name` move sideways right now.
    fn offset(&self, name: &str) -> f32 {
        self.offsets.get(name).copied().unwrap_or(0.0)
    }

    /// Moves each column toward its new sideways place and notes its offset for
    /// this frame. Returns whether any column is still moving.
    fn update(
        &mut self,
        names: &[String],
        positions: &[f32],
        width: f32,
        now: Instant,
        reduce: bool,
    ) -> bool {
        let resized = self.width != 0.0 && (self.width - width).abs() > 0.5;
        let snap = std::mem::take(&mut self.snap) || resized;
        self.width = width;
        self.offsets.clear();
        let mut moving = false;
        for (name, &target) in names.iter().zip(positions.iter()) {
            let place = self
                .places
                .entry(name.clone())
                .or_insert_with(|| motion::GlideValue::new(target));
            if snap {
                place.snap(target, now);
            } else {
                moving |= place.set(target, now, reduce);
            }
            let offset = place.value() - target;
            let offset = if offset.abs() < 0.01 { 0.0 } else { offset };
            self.offsets.insert(name.clone(), offset);
        }
        moving
    }
}

/// The sideways place of each of a list's columns in its table.
fn column_positions(
    page: &ListPage,
    geometry: &TableGeometry,
    list_width: f32,
    rooms: &[ColumnRoom],
) -> Vec<f32> {
    let count = page.columns.len();
    if count == 0 {
        return Vec::new();
    }
    let least = |index| geometry.cell_width(index).least;
    let sizes: Vec<f32> = if geometry.sideways {
        (0..count).map(least).collect()
    } else {
        let gaps = COLUMN_GAP * count.saturating_sub(1) as f32;
        let inner = (list_width - ROW_EDGE - COLUMNS_EDGE - gaps).max(0.0);
        let mut sizes = vec![0.0_f32; count];
        let mut grows = vec![0.0_f32; count];
        let mut frozen = vec![false; count];
        for index in 0..count {
            let room = rooms.get(index).copied().unwrap_or(ColumnRoom::Share(1.0));
            match room {
                ColumnRoom::Fixed(_) | ColumnRoom::Pixels(_) => {
                    sizes[index] = least(index);
                    frozen[index] = true;
                }
                ColumnRoom::Share(share) => {
                    grows[index] = share.max(0.0);
                    frozen[index] = grows[index] <= 0.0;
                }
            }
        }
        loop {
            let used: f32 = (0..count)
                .filter(|&index| frozen[index])
                .map(|index| sizes[index])
                .sum();
            let free = (inner - used).max(0.0);
            let grow_sum: f32 = (0..count)
                .filter(|&index| !frozen[index])
                .map(|index| grows[index])
                .sum();
            if grow_sum <= 0.0 {
                break;
            }
            for index in 0..count {
                if !frozen[index] {
                    sizes[index] = free * grows[index] / grow_sum;
                }
            }
            let mut fixed_one = false;
            for index in 0..count {
                if !frozen[index] && sizes[index] < least(index) {
                    sizes[index] = least(index);
                    frozen[index] = true;
                    fixed_one = true;
                }
            }
            if !fixed_one {
                break;
            }
        }
        sizes
    };
    let mut placed = Vec::with_capacity(count);
    let mut x = ROW_EDGE;
    for size in sizes {
        placed.push(x);
        x += size + COLUMN_GAP;
    }
    placed
}

/// Gives rows drawn outside the uniform list the same element path as the rows it draws,
/// so a row crossing the sight edge keeps gliding without leaving a hole.
struct RowNamespace<E> {
    child: Option<E>,
}

impl<E: IntoElement + 'static> Element for RowNamespace<E> {
    type RequestLayoutState = Option<AnyElement>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut child = self
            .child
            .take()
            .expect("a row namespace is laid out once")
            .into_any_element();
        let layout_id =
            window.with_element_namespace("list-rows", |window| child.request_layout(window, cx));
        (layout_id, Some(child))
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(child) = child.as_mut() {
            window.with_element_namespace("list-rows", |window| {
                let _ = child.prepaint(window, cx);
            });
        }
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(child) = child.as_mut() {
            window.with_element_namespace("list-rows", |window| {
                child.paint(window, cx);
            });
        }
    }
}

/// The stable number of a row's own key, or `None` when it has none.
fn row_key_hash(key: &Json) -> Option<u64> {
    if key.is_null() {
        return None;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    Some(hasher.finish())
}

/// Whether every row of `page` has a key that can tell it apart.
fn page_keyed(page: &ListPage) -> bool {
    page.row_keys.len() == page.rows.len() && !page.row_keys.iter().any(Json::is_null)
}

/// The rows of `count` that fall in the sight of a list scrolled to `offset_y`.
fn visible_rows(count: usize, offset_y: Pixels, height: Pixels) -> Range<usize> {
    if count == 0 || height <= px(0.0) {
        return 0..0;
    }
    let top = (-f32::from(offset_y)).max(0.0) as f64;
    let sight = f32::from(height) as f64;
    let row = sizes::ROW_HEIGHT as f64;
    let first = ((top / row).floor() as usize).min(count);
    let last = (((top + sight) / row).ceil() as usize).clamp(first, count);
    first..last
}

/// The key number and page place of every row in `range`, or `None` when one has no
/// key or two share one.
fn visible_keys(page: &ListPage, range: Range<usize>) -> Option<Vec<(usize, u64)>> {
    let mut seen = HashSet::new();
    let mut keys = Vec::with_capacity(range.len());
    for index in range {
        let hash = row_key_hash(page.row_keys.get(index)?)?;
        if !seen.insert(hash) {
            return None;
        }
        keys.push((index, hash));
    }
    Some(keys)
}

/// One list's rows under its column names.
pub struct ListView {
    /// The id of the list this view shows, so changes name it as their origin.
    list_id: Option<String>,
    /// What a person chose in each list, by the list's id, shared with the window.
    choices: FindBook,
    /// How many rows match the page shown, shared with the window for the header's aside.
    matching: MatchingCell,
    /// The field at the right end of the header that searches the open list.
    search_input: Option<Entity<TextInput>>,
    /// The subscription to the search field's changes.
    search_events: Option<Subscription>,
    /// The read asked for after a pause in typing in the search field.
    search_debounce: Option<Task<()>>,
    /// The window's own focus handle, to give the keyboard back to.
    window_focus: Option<FocusHandle>,
    /// The workspace's store, when the window has one.
    store: Option<Entity<Store>>,
    /// The form for a new row, when it is open under the rows.
    form: Option<Entity<NewRowForm>>,
    /// The subscription to the open form's events.
    form_events: Option<Subscription>,
    /// The tab stop of the `New row` line.
    new_row_focus: Option<FocusHandle>,
    /// Where the rows and the open form are scrolled to.
    form_scroll: ScrollHandle,
    /// Where a sideways scrollbar stands: the table's room without the `Columns` end.
    room_scroll: ScrollHandle,
    /// The sideways place the room scroll was last left at, to follow the table's handle.
    room_scroll_at: StateCell<Pixels>,
    /// Where the rows stand on screen, for finding the row under the pointer.
    rows_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// How wide the list's own room is, measured when it is first drawn.
    room_width: Rc<StateCell<f32>>,
    /// The room the list itself has on screen.
    room: Room,
    /// The row the pointer is over.
    hovered_row: Option<usize>,
    /// Each row's menu, made when its mark is first shown.
    row_menus: Rc<RefCell<HashMap<usize, RowMenuEntry>>>,
    /// The keys of the rows a person ticked.
    selected: Vec<Json>,
    /// Each row's tick box, made when its box is first shown.
    tick_boxes: Rc<RefCell<HashMap<usize, TickBoxEntry>>>,
    /// The quiet line above the column names while rows are ticked.
    selection_bar: Option<Entity<SelectionBar>>,
    /// Keeps the selection line for its leave fade after the last row is unticked.
    selection_leave: motion::Leave<Entity<SelectionBar>>,
    /// The subscription to the selection line's events.
    selection_events: Option<Subscription>,
    /// A row whose menu the picture tool asks to see open.
    open_menu_row: StateCell<Option<usize>>,
    /// The figures the list shows above its rows, from the chosen process or the list.
    tiles: Vec<Block>,
    /// The columns last shown, for the row of filters while a read has failed.
    filter_columns: Vec<ListColumn>,
    /// The row of filters above the column names, made when it is first shown.
    filter_bar: Option<Entity<FilterBar>>,
    /// The subscription to the row of filters' events.
    filter_events: Option<Subscription>,
    /// The process whose rows are shown, when only one.
    scope: Option<String>,
    page: Option<ListPage>,
    /// Where the list is in its pages, and how many rows its pages hold.
    pages: list_pages::Pages,
    rooms: Vec<ColumnRoom>,
    /// How many characters the longest text of each column has.
    longest: Vec<usize>,
    name_column: Option<usize>,
    /// What the header row keeps for the column menu and the Columns list.
    column_state: list_columns::ColumnState,
    problem: Option<String>,
    /// Where the rows are scrolled to. Held here so the place is kept while another view
    /// is on screen.
    scroll: UniformListScrollHandle,
    /// The row the keyboard is on.
    cursor: Option<usize>,
    /// The row whose record is open beside the list, when one is.
    picked_row: Option<usize>,
    /// A row that is to be shown as soon as it is found.
    sought: Option<list_seek::Sought>,
    /// The switch between the list's views and the board it shows.
    views: list_views::ListViewState,
    /// How the rows move and settle.
    rows_motion: RowsMotion,
    /// How the columns slide sideways when they move, show or hide.
    columns_motion: ColumnsMotion,
}

impl Default for ListView {
    fn default() -> Self {
        Self {
            list_id: None,
            choices: FindBook::default(),
            matching: MatchingCell::default(),
            search_input: None,
            search_events: None,
            search_debounce: None,
            window_focus: None,
            store: None,
            form: None,
            form_events: None,
            new_row_focus: None,
            form_scroll: ScrollHandle::new(),
            room_scroll: ScrollHandle::new(),
            room_scroll_at: StateCell::new(px(0.0)),
            rows_bounds: Rc::new(RefCell::new(None)),
            room_width: Rc::new(StateCell::new(0.0)),
            room: Room::new(),
            hovered_row: None,
            row_menus: Rc::new(RefCell::new(HashMap::new())),
            selected: Vec::new(),
            tick_boxes: Rc::new(RefCell::new(HashMap::new())),
            selection_bar: None,
            selection_leave: motion::Leave::new(),
            selection_events: None,
            open_menu_row: StateCell::new(None),
            tiles: Vec::new(),
            filter_columns: Vec::new(),
            filter_bar: None,
            filter_events: None,
            scope: None,
            page: None,
            pages: list_pages::Pages::default(),
            rooms: Vec::new(),
            longest: Vec::new(),
            name_column: None,
            column_state: Default::default(),
            problem: None,
            scroll: UniformListScrollHandle::new(),
            cursor: None,
            picked_row: None,
            sought: None,
            views: list_views::ListViewState::default(),
            rows_motion: RowsMotion::default(),
            columns_motion: ColumnsMotion::default(),
        }
    }
}

impl ListView {
    pub fn new() -> Self {
        Self::default()
    }

    /// Tells the view which list it shows, so changes made here name that list.
    pub fn set_list(&mut self, list: impl Into<String>, cx: &mut Context<Self>) {
        let list = list.into();
        if self.list_id.as_deref() != Some(list.as_str()) {
            self.list_id = Some(list.clone());
            self.picked_row = None;
            self.sought = None;
            self.selected.clear();
            self.tick_boxes.borrow_mut().clear();
            self.selection_bar = None;
            self.selection_leave = motion::Leave::new();
            self.selection_events = None;
            self.search_debounce = None;
            self.views.clear();
            self.rows_motion.stand();
            self.drop_filter_bar();
            let text = self
                .choices
                .borrow()
                .get(&list)
                .map(|choices| choices.search.clone())
                .unwrap_or_default();
            if let Some(input) = self.search_input.clone() {
                input.update(cx, |input, cx| {
                    if input.text() != text {
                        input.set_text(text, cx);
                    }
                });
            }
            cx.notify();
        }
    }

    /// Tells the view the window's own focus handle, to give the keyboard back to.
    pub fn set_window_focus(&mut self, handle: FocusHandle) {
        self.window_focus = Some(handle);
    }

    /// Tells the view which process's rows it shows, for the row of filters to ask with.
    pub fn set_scope(&mut self, scope: Option<String>, cx: &mut Context<Self>) {
        if self.scope != scope {
            self.scope = scope;
            self.rows_motion.stand();
            self.drop_filter_bar();
            cx.notify();
        }
    }

    /// Drops the row of filters, so it is made again with the current columns and process.
    fn drop_filter_bar(&mut self) {
        self.filter_bar = None;
        self.filter_events = None;
    }

    /// The search field at the right end of a list's header line.
    pub fn search_element(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let input = if let Some(input) = self.search_input.clone() {
            input
        } else {
            let initial = self.current_choices().search;
            let input =
                cx.new(|cx| TextInput::new(window, cx).with_placeholder("Search this list"));
            if !initial.is_empty() {
                input.update(cx, |input, cx| input.set_text(initial, cx));
            }
            let events = cx.subscribe_in(
                &input,
                window,
                |this: &mut ListView, input, event: &TextInputEvent, _window, cx| {
                    if let TextInputEvent::Changed = event {
                        this.search_changed(input.clone(), cx);
                    }
                },
            );
            self.search_input = Some(input.clone());
            self.search_events = Some(events);
            input
        };
        let colors = cx.theme().colors;
        let focused = input.focus_handle(cx).is_focused(window);
        div()
            .w(px(160.0))
            .flex_none()
            .key_context("ListSearch")
            .on_action(cx.listener(Self::on_search_down))
            .on_action(cx.listener(Self::on_search_escape))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .h(px(sizes::CONTROL_HEIGHT))
                    .w_full()
                    .px(px(8.0))
                    .rounded(px(sizes::CORNER_CONTROL))
                    .border_1()
                    .border_color(if focused { colors.focus } else { colors.edge })
                    .when(focused, move |this| {
                        this.shadow(vec![
                            gpui::BoxShadow::new(px(0.0), px(0.0), colors.halo)
                                .spread_radius(px(3.0)),
                        ])
                    })
                    .bg(colors.field)
                    .overflow_hidden()
                    .text_body()
                    .text_color(colors.ink)
                    .child(
                        gpui::svg()
                            .data(icons::SEARCH)
                            .flex_none()
                            .size(px(14.0))
                            .text_color(colors.soft),
                    )
                    .child(input),
            )
            .into_any_element()
    }

    /// Puts the keyboard in the search field and selects what it holds.
    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = self.search_input.clone() {
            let handle = input.focus_handle(cx);
            handle.focus(window, cx);
            input.update(cx, |input, cx| input.select_all(cx));
        }
    }

    /// Takes a change to the search field's text and reads the list again after a pause.
    fn search_changed(&mut self, input: Entity<TextInput>, cx: &mut Context<Self>) {
        let text = input.read(cx).text().to_string();
        if self.list_id.is_none() || self.current_choices().search == text {
            return;
        }
        self.change_choices(|choices| choices.search = text);
        self.schedule_search(cx);
        cx.notify();
    }

    /// Asks for the list to be read again 250 ms after the search text last changed.
    fn schedule_search(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            this.update(cx, |_this, cx| {
                cx.emit(ListNotice::FindChanged {
                    clear_selection: true,
                });
                cx.notify();
            })
            .ok();
        });
        self.search_debounce = Some(task);
    }

    /// Down in the search field puts the keyboard on the first row, or the board's first
    /// card, as Down on the window does.
    fn on_search_down(&mut self, _: &ListSearchDown, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_board_first(window, cx) {
            cx.stop_propagation();
            return;
        }
        if self.focus_calendar_first(window, cx) {
            cx.stop_propagation();
            return;
        }
        if self.focus_timeline_first(window, cx) {
            cx.stop_propagation();
            return;
        }
        if let Some(handle) = self.window_focus.clone() {
            window.focus(&handle, cx);
        }
        self.move_cursor(1, cx);
        cx.stop_propagation();
    }

    /// Esc in the search field clears its text and search, or with none gives the keyboard
    /// back to the window.
    fn on_search_escape(
        &mut self,
        _: &ListSearchEscape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self
            .search_input
            .as_ref()
            .map(|input| input.read(cx).text().to_string())
            .unwrap_or_default();
        if !text.is_empty() {
            self.search_debounce = None;
            self.change_choices(|choices| choices.search.clear());
            if let Some(input) = self.search_input.clone() {
                input.update(cx, |input, cx| input.clear(cx));
            }
            cx.emit(ListNotice::FindChanged {
                clear_selection: true,
            });
            cx.notify();
        } else if let Some(handle) = self.window_focus.clone() {
            window.focus(&handle, cx);
        }
        cx.stop_propagation();
    }

    /// The id of the list this view shows, when it has been told.
    pub fn list_id(&self) -> Option<&str> {
        self.list_id.as_deref()
    }

    /// What a person may have chosen in each list, shared with the window.
    pub fn find_book(&self) -> FindBook {
        self.choices.clone()
    }

    /// How many rows match the page shown, shared with the window.
    pub fn matching_count(&self) -> MatchingCell {
        self.matching.clone()
    }

    /// The words that say how many rows match, for the filter row's right end.
    fn matching_text(&self, cx: &gpui::App) -> Option<String> {
        let matching = self.matching.get()?;
        let id = self.list_id.as_ref()?;
        let total = self.store.as_ref().and_then(|store| {
            let store = store.read(cx);
            let list = store.lists().iter().find(|list| &list.id == id)?;
            match &self.scope {
                Some(scope) => list
                    .scopes
                    .iter()
                    .find(|scope_item| &scope_item.name == scope)
                    .map(|scope_item| scope_item.count),
                None => list.count,
            }
        });
        Some(matching_words(matching, total))
    }

    /// Gives the filter row the count at its right end.
    fn refresh_filter_count(&self, cx: &mut Context<Self>) {
        let words = self.matching_text(cx);
        if let Some(bar) = self.filter_bar.clone() {
            bar.update(cx, |bar, cx| bar.set_count_words(words, cx));
        }
    }

    /// What the person chose in the list this view shows, or the empty choice.
    pub(crate) fn current_choices(&self) -> ListChoices {
        self.list_id
            .as_ref()
            .and_then(|id| self.choices.borrow().get(id).cloned())
            .unwrap_or_default()
    }

    /// Changes what the person chose in the list this view shows, and keeps it.
    pub(crate) fn change_choices(&mut self, change: impl FnOnce(&mut ListChoices)) {
        let Some(id) = self.list_id.clone() else {
            return;
        };
        let mut book = self.choices.borrow_mut();
        change(book.entry(id).or_default());
    }

    /// Opens the row of filters, or closes it again when it is open.
    pub fn toggle_filters(&mut self, cx: &mut Context<Self>) {
        self.change_choices(|choices| choices.filters_open = !choices.filters_open);
        cx.notify();
    }

    /// Chooses a saved view: its filters and sort become the list's, and it is read again.
    pub fn apply_view(&mut self, view: SavedView, cx: &mut Context<Self>) {
        self.change_choices(|choices| {
            choices.view = Some(view.name.clone());
            choices.filters = view.filters.clone();
            choices.sort = view.sort.clone();
        });
        self.sync_filter_bar(cx);
        cx.emit(ListNotice::FindChanged {
            clear_selection: true,
        });
        cx.notify();
    }

    /// Puts the list in step with choices set from outside, such as the filters a block
    /// gives when clicked: the search field empties, the row of filters shows them, and
    /// the list starts again among the rows that match.
    pub fn sync_choices_from_outside(&mut self, cx: &mut Context<Self>) {
        self.search_debounce = None;
        let search = self.current_choices().search;
        if let Some(input) = self.search_input.clone() {
            input.update(cx, |input, cx| {
                if input.text() != search {
                    input.set_text(search, cx);
                }
            });
        }
        self.sync_filter_bar(cx);
        self.restart(true, cx);
    }

    /// Clears the search text and every filter, keeping the sort, and reads the list again.
    pub fn clear_search_and_filters(&mut self, cx: &mut Context<Self>) {
        self.search_debounce = None;
        self.change_choices(|choices| {
            choices.search.clear();
            choices.filters.clear();
        });
        if let Some(input) = self.search_input.clone() {
            input.update(cx, |input, cx| input.clear(cx));
        }
        self.sync_filter_bar(cx);
        cx.emit(ListNotice::FindChanged {
            clear_selection: true,
        });
        cx.notify();
    }

    /// Leaves the chosen saved view: no filters and no sort, and the list is read again.
    pub fn leave_view(&mut self, cx: &mut Context<Self>) {
        self.change_choices(|choices| {
            choices.view = None;
            choices.filters.clear();
            choices.sort = None;
        });
        self.sync_filter_bar(cx);
        cx.emit(ListNotice::FindChanged {
            clear_selection: true,
        });
        cx.notify();
    }

    /// Gives the row of filters the filters chosen outside it.
    fn sync_filter_bar(&mut self, cx: &mut Context<Self>) {
        let filters = self.current_choices().filters;
        if let Some(bar) = self.filter_bar.clone() {
            bar.update(cx, |bar, cx| bar.set_filters(filters, cx));
        }
    }

    /// The row of filters above the column names, when it is shown.
    fn filter_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let choices = self.current_choices();
        if !choices.filters_open && choices.filters.is_empty() {
            return None;
        }
        Some(self.ensure_filter_bar(window, cx).into_any_element())
    }

    /// Makes the row of filters the first time it is shown, or gives the one there is.
    fn ensure_filter_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<FilterBar> {
        if let Some(bar) = self.filter_bar.clone() {
            return bar;
        }
        let columns = self.filter_columns.clone();
        let list_id = self.list_id.clone().unwrap_or_default();
        let scope = self.scope.clone();
        let store = self.store.clone();
        let filters = self.current_choices().filters;
        let bar = cx.new(|cx| FilterBar::new(window, &columns, list_id, scope, store, filters, cx));
        let events = cx.subscribe_in(
            &bar,
            window,
            |this: &mut ListView, _, event: &FilterBarEvent, _window, cx| {
                this.filter_bar_event(event, cx);
            },
        );
        let count = self.matching_text(cx);
        bar.update(cx, |bar, cx| bar.set_count_words(count, cx));
        self.filter_bar = Some(bar.clone());
        self.filter_events = Some(events);
        bar
    }

    /// Scrolls the table sideways to `fraction` of the way across `viewport_width`, for
    /// pictures.
    pub fn scroll_sideways_for_scene(
        &mut self,
        fraction: f32,
        viewport_width: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.page.as_ref() else {
            return;
        };
        let geometry = self.table_geometry(page, viewport_width);
        let max = (geometry.table_width - viewport_width).max(0.0);
        let handle = self.sideways_handle();
        let offset = handle.offset();
        handle.set_offset(point(px(-max * fraction), offset.y));
        cx.notify();
    }

    /// Puts the list into a chosen sort, search, filters and view, for pictures.
    pub fn set_find_for_scene(
        &mut self,
        sort: Option<SortBy>,
        search: &str,
        filters: Vec<Filter>,
        view: Option<&str>,
        filters_open: bool,
        cx: &mut Context<Self>,
    ) {
        self.search_debounce = None;
        self.rows_motion.stand();
        let search = search.to_string();
        self.change_choices(|choices| {
            choices.sort = sort;
            choices.search = search.clone();
            choices.filters = filters;
            choices.filters_open = filters_open;
            choices.view = view.map(str::to_string);
        });
        if let Some(input) = self.search_input.clone() {
            let text = search.clone();
            input.update(cx, |input, cx| {
                if input.text() != text {
                    input.set_text(text, cx);
                }
            });
        }
        self.sync_filter_bar(cx);
        cx.notify();
    }

    /// Opens the row of filters and its list of columns, for pictures.
    pub fn open_filter_chooser_for_scene(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_choices(|choices| choices.filters_open = true);
        let bar = self.ensure_filter_bar(window, cx);
        bar.update(cx, |bar, cx| bar.open_add_for_scene(window, cx));
        cx.notify();
    }

    /// Opens one column's values in the row of filters, with the given counts, for pictures.
    pub fn show_filter_values_for_scene(
        &mut self,
        window: &mut Window,
        column: &str,
        values: Vec<ValueCount>,
        more: bool,
        cx: &mut Context<Self>,
    ) {
        self.change_choices(|choices| choices.filters_open = true);
        let bar = self.ensure_filter_bar(window, cx);
        bar.update(cx, |bar, cx| {
            bar.show_values_for_scene(window, column, values, more, cx)
        });
        cx.notify();
    }

    /// Takes a change to the filters the row of filters made.
    fn filter_bar_event(&mut self, event: &FilterBarEvent, cx: &mut Context<Self>) {
        let FilterBarEvent::Filters(filters) = event;
        let filters = filters.clone();
        self.change_choices(|choices| choices.filters = filters);
        cx.emit(ListNotice::FindChanged {
            clear_selection: true,
        });
        cx.notify();
    }

    /// One click on a column's name: lowest first, then highest first, then the view's own
    /// order again.
    pub fn cycle_sort(&mut self, column: &str, cx: &mut Context<Self>) {
        let next = match self.current_choices().sort {
            Some(SortBy {
                column: sorted,
                descending,
            }) if sorted == column => {
                if descending {
                    None
                } else {
                    Some(SortBy {
                        column: column.to_string(),
                        descending: true,
                    })
                }
            }
            _ => Some(SortBy {
                column: column.to_string(),
                descending: false,
            }),
        };
        self.change_choices(|choices| choices.sort = next);
        cx.emit(ListNotice::FindChanged {
            clear_selection: false,
        });
        cx.notify();
    }

    /// Puts the list back at its top and drops what belonged to the rows shown before it is
    /// read again, keeping the ticked rows and an open new-row form unless `clear_selection`
    /// is true.
    pub fn restart(&mut self, clear_selection: bool, cx: &mut Context<Self>) {
        self.pages.restart();
        self.rows_motion.stand();
        self.row_menus.borrow_mut().clear();
        self.tick_boxes.borrow_mut().clear();
        if clear_selection {
            self.selected.clear();
            self.selection_bar = None;
            self.selection_leave = motion::Leave::new();
            self.selection_events = None;
        }
        self.hovered_row = None;
        self.cursor = None;
        self.picked_row = None;
        self.matching.set(None);
        self.scroll = UniformListScrollHandle::new();
        self.form_scroll = ScrollHandle::new();
        self.refresh_filter_count(cx);
        cx.notify();
    }

    /// Tells the view which figures to show above its rows.
    pub fn set_tiles(&mut self, tiles: Vec<Block>, cx: &mut Context<Self>) {
        if self.tiles != tiles {
            self.tiles = tiles;
            cx.notify();
        }
    }

    /// Hands the view the workspace's store, so it can read link choices and change rows.
    pub fn set_store(&mut self, store: Entity<Store>, cx: &mut Context<Self>) {
        if self.store.as_ref() != Some(&store) {
            self.store = Some(store);
            cx.notify();
        }
    }

    /// Shows these columns and rows.
    pub fn show(&mut self, page: ListPage, cx: &mut Context<Self>) {
        let page_changed = self.pages.take_upon_show(&page);
        self.column_state.show();
        self.row_menus.borrow_mut().clear();
        self.tick_boxes.borrow_mut().clear();
        self.open_menu_row.set(None);
        if page_changed {
            self.selected.clear();
            self.selection_bar = None;
            self.selection_events = None;
            self.cursor = None;
            self.picked_row = None;
            self.scroll = UniformListScrollHandle::new();
            self.form_scroll = ScrollHandle::new();
            self.columns_motion.reset();
        }
        list_select::prune(&mut self.selected, &page.row_keys);
        if self.selected.is_empty() {
            if self.selection_bar.is_some() {
                self.selection_leave.close(cx);
            }
            self.selection_bar = None;
            self.selection_events = None;
        } else if let Some(bar) = &self.selection_bar {
            let count = self.selected.len();
            bar.update(cx, |bar, cx| bar.set_count(count, cx));
        }
        self.hovered_row = None;
        if self.filter_columns != page.columns {
            self.filter_columns = page.columns.clone();
            self.drop_filter_bar();
        }
        self.rooms = page.rooms();
        self.longest = page.longest();
        self.name_column = page.name_column();
        // The keyboard's row stays where it is while that row still exists.
        self.cursor = self.cursor.filter(|&row| row < page.rows.len());
        self.picked_row = self.picked_row.filter(|&row| row < page.rows.len());
        self.matching.set(page.matching);
        let old_page = self.page.replace(page);
        let now = cx.background_executor().now();
        self.note_rows(old_page.as_ref(), now, page_changed);
        self.problem = None;
        self.sync_views_after_show();
        self.reload_calendar(cx);
        self.reload_timeline(cx);
        self.refresh_filter_count(cx);
        self.find_sought(cx);
        cx.notify();
    }

    /// Compares the rows now in sight with those of the page shown before and tells the
    /// rows how to move.
    fn note_rows(&mut self, old: Option<&ListPage>, now: Instant, page_changed: bool) {
        let hidden = self.shows_board() || self.shows_calendar() || self.shows_timeline();
        let scroll = self.sideways_handle();
        let offset_y = scroll.offset().y;
        let height = scroll.bounds().size.height;
        let standing = std::mem::take(&mut self.rows_motion.standing);
        let Some(new) = self.page.as_ref() else {
            return;
        };
        let new_keyed = page_keyed(new);
        let motion = &mut self.rows_motion;
        motion.prune(now);
        motion.keyed = new_keyed;
        let still = |motion: &mut RowsMotion| {
            motion.entering.clear();
            motion.changed.clear();
            motion.on_top.clear();
            motion.gliding_until = None;
            motion.snap = true;
        };
        if !new_keyed {
            still(motion);
            motion.snap = false;
            return;
        }
        let Some(old) = old.filter(|old| page_keyed(old)) else {
            still(motion);
            return;
        };
        if standing || page_changed || hidden {
            still(motion);
            return;
        }
        let appended = new.rows.len() > old.rows.len()
            && !old.rows.is_empty()
            && old.row_keys.iter().zip(&new.row_keys).all(|(a, b)| a == b);
        if appended {
            still(motion);
            return;
        }
        let (Some(old_keys), Some(new_keys)) = (
            visible_keys(old, visible_rows(old.rows.len(), offset_y, height)),
            visible_keys(new, visible_rows(new.rows.len(), offset_y, height)),
        ) else {
            still(motion);
            return;
        };
        let old_map: HashMap<u64, usize> = old_keys
            .iter()
            .map(|&(index, hash)| (hash, index))
            .collect();
        let new_set: HashSet<u64> = new_keys.iter().map(|&(_, hash)| hash).collect();
        let old_cut_off = old
            .matching
            .is_some_and(|total| total > old.rows.len() as u64);
        let added: Vec<u64> = new_keys
            .iter()
            .filter(|&&(index, hash)| {
                if old_map.contains_key(&hash) {
                    return false;
                }
                let key = &new.row_keys[index];
                if old.row_keys.iter().any(|old_key| old_key == key) {
                    return false;
                }
                !(old_cut_off && index + 1 == new.rows.len())
            })
            .map(|&(_, hash)| hash)
            .collect();
        let removed = old_keys
            .iter()
            .filter(|&&(_, hash)| !new_set.contains(&hash))
            .count();
        let mut changed_cells = Vec::new();
        let mut moved_changed = Vec::new();
        let mut changed_rows = 0usize;
        let mut moved_rows = false;
        for &(new_index, hash) in &new_keys {
            let Some(&old_index) = old_map.get(&hash) else {
                continue;
            };
            if old_index != new_index {
                moved_rows = true;
            }
            let old_cells = &old.rows[old_index];
            let new_cells = &new.rows[new_index];
            if old_cells == new_cells {
                continue;
            }
            changed_rows += 1;
            if old_index == new_index {
                for column in 0..old_cells.len().max(new_cells.len()) {
                    if old_cells.get(column) != new_cells.get(column) {
                        changed_cells.push((hash, column));
                    }
                }
            } else {
                moved_changed.push(hash);
            }
        }
        let sight = old_keys.len().max(new_keys.len());
        if sight >= 2 && (added.len() + removed + changed_rows) * 2 > sight {
            still(motion);
            return;
        }
        motion.entering.retain(|hash, _| new_set.contains(hash));
        motion.changed.retain(|(hash, _), _| new_set.contains(hash));
        motion.on_top.retain(|hash, _| new_set.contains(hash));
        for &hash in &added {
            motion.entering.entry(hash).or_insert(now);
        }
        for (hash, column) in changed_cells {
            motion.next_change = motion.next_change.wrapping_add(1);
            let generation = motion.next_change;
            motion.changed.insert((hash, column), (generation, now));
        }
        for hash in moved_changed {
            motion.on_top.entry(hash).or_insert(now);
        }
        if !added.is_empty() || removed > 0 || moved_rows {
            motion.gliding_until = Some(now + motion::GLIDE + Duration::from_millis(120));
        }
    }

    /// Shows nothing, while another list is being read.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.pages.reset();
        self.rows_motion.stand();
        self.columns_motion.reset();
        self.close_form(cx);
        self.search_debounce = None;
        self.column_state.clear();
        self.row_menus.borrow_mut().clear();
        self.tick_boxes.borrow_mut().clear();
        self.selected.clear();
        self.selection_bar = None;
        self.selection_leave = motion::Leave::new();
        self.selection_events = None;
        self.hovered_row = None;
        self.tiles.clear();
        self.filter_columns.clear();
        self.drop_filter_bar();
        self.matching.set(None);
        self.page = None;
        self.views.clear();
        self.rooms.clear();
        self.name_column = None;
        self.problem = None;
        self.cursor = None;
        self.picked_row = None;
        // Another list starts at its top.
        self.scroll = UniformListScrollHandle::new();
        self.form_scroll = ScrollHandle::new();
        cx.notify();
    }

    /// Goes back to the first row.
    pub fn to_top(&mut self, cx: &mut Context<Self>) {
        self.pages.first_page();
        self.rows_motion.stand();
        self.close_form(cx);
        self.column_state.show();
        self.row_menus.borrow_mut().clear();
        self.tick_boxes.borrow_mut().clear();
        self.selected.clear();
        self.selection_bar = None;
        self.selection_leave = motion::Leave::new();
        self.selection_events = None;
        self.hovered_row = None;
        self.cursor = None;
        self.picked_row = None;
        self.matching.set(None);
        self.drop_filter_bar();
        self.scroll = UniformListScrollHandle::new();
        self.form_scroll = ScrollHandle::new();
        cx.notify();
    }

    /// Drops the open form of a new row, if there is one.
    fn close_form(&mut self, cx: &mut Context<Self>) {
        if self.form.take().is_some() {
            let x = self.form_scroll.offset().x;
            let base = self.scroll.0.borrow().base_handle.clone();
            base.set_offset(point(x, base.offset().y));
            self.rows_motion.snap = false;
            self.rows_motion.gliding_until =
                Some(cx.background_executor().now() + motion::GLIDE + Duration::from_millis(120));
        }
        self.form_events = None;
    }

    /// Opens the short form for a new row under the rows, when the list allows adding one.
    pub fn open_new_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.form.is_some() {
            return;
        }
        self.start_new_row(&[], window, cx);
    }

    /// Opens the short form for a new row with some fields already filled in, each value
    /// given by the form field's name and the text it starts with. A form already open with
    /// nothing in it is replaced; one with a value stays and takes the keyboard.
    pub fn open_new_row_with_values(
        &mut self,
        values: &[(&str, &str)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(form) = self.form.clone() {
            if form.read(cx).is_untouched() {
                self.close_form(cx);
            } else {
                form.update(cx, |form, cx| form.focus_start(window, cx));
                return;
            }
        }
        self.start_new_row(values, window, cx);
    }

    /// Builds the new-row form, starting its fields from `values` where they match.
    fn start_new_row(
        &mut self,
        values: &[(&str, &str)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.page.as_ref() else {
            return;
        };
        let Some(edit) = page.edit.as_ref() else {
            return;
        };
        if !edit.can_add {
            return;
        }
        let table = edit.table.clone();
        let mut fields = Vec::new();
        let mut field_of_column = Vec::new();
        for (index, column) in page.columns.iter().enumerate() {
            if let Some(Some(spec)) = edit.fields.get(index)
                && spec.kind != FieldKind::File
            {
                field_of_column.push(Some(fields.len()));
                fields.push((column.name.clone(), spec.clone()));
            } else {
                field_of_column.push(None);
            }
        }
        let origin = Origin::List {
            list: self.list_id.clone().unwrap_or_default(),
        };
        let store = self.store.clone();
        let layout = page.columns.iter().find_map(|column| column.form.clone());
        let form = if let Some(layout) = layout {
            cx.new(|cx| {
                NewRowForm::new_with_layout(window, origin, table, fields, layout, store, cx)
            })
        } else {
            let slots: Vec<FormSlot> = page
                .columns
                .iter()
                .enumerate()
                .map(|(index, _)| FormSlot {
                    field: field_of_column.get(index).copied().flatten(),
                    room: self
                        .rooms
                        .get(index)
                        .copied()
                        .unwrap_or(blank_core::ColumnRoom::Share(1.0)),
                    least: self.least_of(index),
                })
                .collect();
            cx.new(|cx| NewRowForm::new(window, origin, table, fields, store, cx).with_slots(slots))
        };
        if !values.is_empty() {
            form.update(cx, |form, cx| form.start_fields(values, cx));
        }
        let events = cx.subscribe(&form, |this, _, event: &FormEvent, cx| match event {
            FormEvent::Added { change } => {
                let change = *change;
                this.close_form(cx);
                this.tell("Added.", ToastTone::Good, change, cx);
                cx.notify();
            }
            FormEvent::Closed => {
                this.close_form(cx);
                cx.notify();
            }
        });
        let x = self.scroll.0.borrow().base_handle.offset().x;
        let y = self.form_scroll.offset().y;
        self.form_scroll.set_offset(point(x, y));
        self.form = Some(form);
        self.form_events = Some(events);
        self.rows_motion.snap = true;
        cx.notify();
    }

    /// How many rows are shown, once the list has been read.
    pub fn row_count(&self) -> Option<usize> {
        self.page.as_ref().map(|page| page.rows.len())
    }

    /// Puts the keyboard on `row`, or on the last row when the list has fewer, and keeps
    /// that row in view.
    fn set_cursor(&mut self, row: usize, cx: &mut Context<Self>) {
        let count = self.page.as_ref().map_or(0, |page| page.rows.len());
        if count == 0 {
            return;
        }
        let row = row.min(count - 1);
        self.cursor = Some(row);
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Moves the keyboard's row down by `by` rows, or up when `by` is negative, and keeps it
    /// in view. The first press puts it on the first row in view.
    pub fn move_cursor(&mut self, by: isize, cx: &mut Context<Self>) {
        let row = match self.cursor {
            Some(row) => row.saturating_add_signed(by),
            None => self.first_row_in_view(),
        };
        self.set_cursor(row, cx);
    }

    /// Moves the keyboard's row a screenful down, or up when `down` is false. One row of
    /// the screen before stays in view. Without a row yet, it starts from the first one
    /// in view.
    pub fn move_cursor_page(&mut self, down: bool, cx: &mut Context<Self>) {
        let page = self.rows_in_view().saturating_sub(1).max(1);
        let from = self.cursor.unwrap_or_else(|| self.first_row_in_view());
        let row = if down {
            from.saturating_add(page)
        } else {
            from.saturating_sub(page)
        };
        self.set_cursor(row, cx);
    }

    /// Puts the keyboard on the first row, or with `last` on the last row that has been
    /// read. A long list reads on from there.
    pub fn move_cursor_to_end(&mut self, last: bool, cx: &mut Context<Self>) {
        self.set_cursor(if last { usize::MAX } else { 0 }, cx);
    }

    /// The first row that is wholly in view.
    fn first_row_in_view(&self) -> usize {
        let scrolled = -f32::from(self.scroll.0.borrow().base_handle.offset().y);
        (scrolled.max(0.0) / sizes::ROW_HEIGHT).ceil() as usize
    }

    /// How many whole rows fit on screen. At least one.
    fn rows_in_view(&self) -> usize {
        let height = f32::from(self.scroll.0.borrow().base_handle.bounds().size.height);
        ((height / sizes::ROW_HEIGHT) as usize).max(1)
    }

    /// Opens the sheet of the row the keyboard is on.
    pub fn open_cursor(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.cursor {
            self.open_row(row, cx);
        }
    }

    /// The names of the rows that fall in the sight of the list now.
    pub fn names_in_sight(&self) -> Vec<String> {
        let Some(page) = &self.page else {
            return Vec::new();
        };
        let Some(column) = self.name_column else {
            return Vec::new();
        };
        let (offset_y, height) = {
            let handle = self.scroll.0.borrow();
            (
                handle.base_handle.offset().y,
                handle.base_handle.bounds().size.height,
            )
        };
        visible_rows(page.rows.len(), offset_y, height)
            .filter_map(|row| {
                page.rows
                    .get(row)
                    .and_then(|line| line.get(column))
                    .and_then(|cell| cell.as_deref())
                    .map(str::to_string)
            })
            .collect()
    }

    /// The row the keyboard is on, as the list shows it: its cells and the sheet it opens.
    pub fn marked_row(&self, list: &str) -> Option<ContextItem> {
        let row = self.cursor?;
        let page = self.page.as_ref()?;
        let cells = page
            .columns
            .iter()
            .enumerate()
            .map(|(index, column)| {
                let value = page
                    .rows
                    .get(row)
                    .and_then(|line| line.get(index))
                    .and_then(|cell| cell.as_deref());
                Cell {
                    column: column.name.clone(),
                    text: shown_text(column.kind, value),
                }
            })
            .collect();
        let opens = self.name_column.and_then(|column| page.opens(row, column));
        Some(ContextItem::ListRow {
            list: list.to_string(),
            cells,
            opens,
        })
    }

    /// Takes the keyboard off the rows.
    pub fn clear_cursor(&mut self, cx: &mut Context<Self>) {
        if self.cursor.take().is_some() {
            cx.notify();
        }
    }

    /// Says why this list could not be read and drops the page.
    pub fn fail(&mut self, reason: impl Into<String>, cx: &mut Context<Self>) {
        self.pages.failed();
        self.rows_motion.stand();
        self.problem = Some(reason.into());
        self.close_form(cx);
        self.column_state.clear();
        self.row_menus.borrow_mut().clear();
        self.tick_boxes.borrow_mut().clear();
        self.selected.clear();
        self.selection_bar = None;
        self.selection_leave = motion::Leave::new();
        self.selection_events = None;
        self.hovered_row = None;
        self.matching.set(None);
        self.page = None;
        self.rooms.clear();
        self.name_column = None;
        self.cursor = None;
        self.picked_row = None;
        // Another list starts at its top.
        self.scroll = UniformListScrollHandle::new();
        self.form_scroll = ScrollHandle::new();
        cx.notify();
    }

    /// Tells the view which row's record is open beside it, so that row shows as picked.
    pub fn set_picked_row(&mut self, row: Option<usize>, cx: &mut Context<Self>) {
        if self.picked_row != row {
            self.picked_row = row;
            cx.notify();
        }
    }

    /// Asks for the sheet of the thing a row is about: what the cell that names the row
    /// opens. Does nothing when that cell opens nothing.
    pub fn open_row(&mut self, row: usize, cx: &mut Context<Self>) {
        let opens = self
            .page
            .as_ref()
            .and_then(|page| self.name_column.and_then(|column| page.opens(row, column)));
        if let Some(at) = opens {
            if self.picked_row != Some(row) {
                self.picked_row = Some(row);
                cx.notify();
            }
            cx.emit(ListEvent::Opened(at));
        }
    }

    /// The form for a new row, when it is open.
    pub fn form(&self) -> Option<&Entity<NewRowForm>> {
        self.form.as_ref()
    }

    /// Ticks a row by its place, for pictures and tests.
    pub fn tick_row(&mut self, row_index: usize, cx: &mut Context<Self>) {
        self.set_row_ticked(row_index, true, cx);
    }

    /// Puts the pointer's row and opens its menu, for pictures.
    pub fn open_row_menu_for_scene(&mut self, row_index: usize, cx: &mut Context<Self>) {
        self.hovered_row = Some(row_index);
        self.open_menu_row.set(Some(row_index));
        cx.notify();
    }

    /// Whether the row at `row_index` is ticked.
    fn row_selected(&self, row_index: usize) -> bool {
        self.page
            .as_ref()
            .and_then(|page| page.row_keys.get(row_index))
            .is_some_and(|key| list_select::holds(&self.selected, key))
    }

    /// Ticks or unticks the row the keyboard is on.
    pub fn toggle_cursor_ticked(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.cursor else {
            return;
        };
        let ticked = !self.row_selected(row);
        self.set_row_ticked(row, ticked, cx);
    }

    /// Ticks or unticks one row, by its key.
    fn set_row_ticked(&mut self, row_index: usize, ticked: bool, cx: &mut Context<Self>) {
        let Some(key) = self
            .page
            .as_ref()
            .and_then(|page| page.row_keys.get(row_index))
            .cloned()
        else {
            return;
        };
        if key.is_null() {
            return;
        }
        list_select::set_held(&mut self.selected, key, ticked);
        self.refresh_tick_boxes(cx);
        cx.notify();
    }

    /// Gives every tick box shown its row's ticked state.
    fn refresh_tick_boxes(&self, cx: &mut Context<Self>) {
        let entries: Vec<(usize, Entity<TickBox>)> = self
            .tick_boxes
            .borrow()
            .iter()
            .map(|(row, entry)| (*row, entry.tick.clone()))
            .collect();
        for (row, tick) in entries {
            let want = self.row_selected(row);
            if tick.read(cx).is_ticked() != want {
                tick.update(cx, |tick, cx| tick.set_ticked(want, cx));
            }
        }
    }

    /// The tick box of a row, made the first time its box is shown.
    fn ensure_tick_box(
        &self,
        row_index: usize,
        ticked: bool,
        cx: &mut Context<Self>,
    ) -> Entity<TickBox> {
        if let Some(entry) = self.tick_boxes.borrow().get(&row_index) {
            return entry.tick.clone();
        }
        let tick = cx.new(|cx| TickBox::new(cx).with_ticked(ticked));
        let events = cx.subscribe(&tick, move |this, _, event: &TickBoxEvent, cx| {
            let TickBoxEvent::Changed(ticked) = event;
            this.set_row_ticked(row_index, *ticked, cx);
        });
        self.tick_boxes.borrow_mut().insert(
            row_index,
            TickBoxEntry {
                tick: tick.clone(),
                _events: events,
            },
        );
        tick
    }

    /// The row the pointer is over, from where the rows stand on screen.
    fn row_under_pointer(&self, position: Point<Pixels>) -> Option<usize> {
        let bounds = (*self.rows_bounds.borrow())?;
        if !bounds.contains(&position) {
            return None;
        }
        let offset_y = if self.form.is_some() {
            self.form_scroll.offset().y
        } else {
            self.scroll.0.borrow().base_handle.offset().y
        };
        let from_top = position.y - bounds.top() - offset_y;
        if from_top < px(0.0) {
            return None;
        }
        let row = (f32::from(from_top) / sizes::ROW_HEIGHT).floor() as usize;
        let page = self.page.as_ref()?;
        (row < page.rows.len()).then_some(row)
    }

    /// Watches the pointer over the rows so that the row under it is known.
    fn pointer_tracker(&self, cx: &mut Context<Self>) -> AnyElement {
        let bounds_cell = self.rows_bounds.clone();
        let prepaint_cell = bounds_cell.clone();
        let entity = cx.entity().downgrade();
        let paint_entity = entity.clone();
        canvas(
            move |bounds, _, _| {
                *prepaint_cell.borrow_mut() = Some(bounds);
            },
            move |_, _, window, _cx| {
                let entity = paint_entity.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let position = event.position;
                    entity
                        .update(cx, |this, cx| {
                            let row = this.row_under_pointer(position);
                            if this.hovered_row != row {
                                this.hovered_row = row;
                                cx.notify();
                            }
                        })
                        .ok();
                });
                let entity = paint_entity.clone();
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    entity
                        .update(cx, |this, cx| {
                            if this.hovered_row.take().is_some() {
                                cx.notify();
                            }
                        })
                        .ok();
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    /// The menu of a row, made the first time its mark is shown.
    fn ensure_row_menu(&self, row_index: usize, cx: &mut Context<Self>) -> Entity<RowMenu> {
        if let Some(entry) = self.row_menus.borrow().get(&row_index) {
            return entry.menu.clone();
        }
        let page = self.page.as_ref();
        let whom = page.and_then(|page| whom_of(page, row_index));
        let write = whom
            .as_ref()
            .map(|(label, _)| RowMenuItem::new(label.clone()));
        let can_delete = page.and_then(|page| page.edit.as_ref());
        let can_delete = can_delete.is_some_and(|edit| edit.can_delete);
        let delete = can_delete.then(|| RowMenuItem::new("Delete").dangerous());
        let items = write.into_iter().chain(delete).collect();
        let menu = cx.new(|cx| RowMenu::new(items, cx));
        let events = cx.subscribe(&menu, move |this, _, event: &RowMenuEvent, cx| {
            let RowMenuEvent::Taken(which) = event;
            match (which, &whom) {
                (0, Some((_, whom))) => cx.emit(ListEvent::WhatsApp(whom.clone())),
                (0, None) | (1, Some(_)) => this.delete_row(row_index, cx),
                _ => {}
            }
        });
        self.row_menus.borrow_mut().insert(
            row_index,
            RowMenuEntry {
                menu: menu.clone(),
                _events: events,
            },
        );
        menu
    }

    /// Deletes the row at `row_index` by its key.
    fn delete_row(&mut self, row_index: usize, cx: &mut Context<Self>) {
        let Some(page) = self.page.as_ref() else {
            return;
        };
        let Some(edit) = page.edit.as_ref() else {
            return;
        };
        if !edit.can_delete {
            return;
        }
        let Some(key) = page.row_keys.get(row_index).cloned() else {
            return;
        };
        if key.is_null() {
            return;
        }
        let table = edit.table.clone();
        let mut change = JsonMap::new();
        change.insert("op".to_string(), Json::String("delete".to_string()));
        change.insert("table".to_string(), Json::String(table));
        change.insert("key".to_string(), key);
        self.send_changes(vec![Json::Object(change)], ChangeOutcome::DeleteRow, cx);
    }

    /// Deletes every ticked row as one hand change.
    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            return;
        }
        let Some(page) = self.page.as_ref() else {
            return;
        };
        let Some(edit) = page.edit.as_ref() else {
            return;
        };
        if !edit.can_delete {
            return;
        }
        let changes = list_select::delete_changes(&edit.table, &self.selected);
        let count = self.selected.len();
        self.send_changes(changes, ChangeOutcome::DeleteSelection { count }, cx);
    }

    /// Sets one column to one value on every ticked row as one hand change.
    fn set_selected_value(&mut self, column: String, value: Json, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            return;
        }
        let Some(page) = self.page.as_ref() else {
            return;
        };
        let Some(edit) = page.edit.as_ref() else {
            return;
        };
        let changes = list_select::set_changes(&edit.table, &column, &value, &self.selected);
        let count = self.selected.len();
        self.send_changes(changes, ChangeOutcome::SetSelection { count }, cx);
    }

    /// The columns whose edit kind a person can set on every ticked row.
    fn selection_fields(&self) -> Vec<(String, FieldSpec)> {
        let Some(page) = self.page.as_ref() else {
            return Vec::new();
        };
        let Some(edit) = page.edit.as_ref() else {
            return Vec::new();
        };
        let mut fields = Vec::new();
        for (index, column) in page.columns.iter().enumerate() {
            let Some(Some(spec)) = edit.fields.get(index) else {
                continue;
            };
            if matches!(
                spec.kind,
                FieldKind::Choice | FieldKind::Flag | FieldKind::Link
            ) {
                fields.push((column.name.clone(), spec.clone()));
            }
        }
        fields
    }

    /// Tells the window a few words about a change, and the change id that undoes it.
    fn tell(
        &self,
        words: impl Into<String>,
        tone: ToastTone,
        undo: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        cx.emit(ListEvent::Told {
            words: words.into(),
            tone,
            undo,
        });
    }

    /// Esc gives way to the nearest thing first: the form, then the ticked rows.
    /// Returns whether anything was closed or cleared.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        if self.dismiss_columns(cx) {
            return true;
        }
        if self.form.is_some() {
            self.close_form(cx);
            cx.notify();
            return true;
        }
        if !self.selected.is_empty() {
            self.clear_selection(cx);
            return true;
        }
        false
    }

    /// Drops the ticked rows and the line above the column names.
    fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.selected.clear();
        self.refresh_tick_boxes(cx);
        self.selection_leave.close(cx);
        self.selection_bar = None;
        self.selection_events = None;
        cx.notify();
    }

    /// Sends changes to the list's table as one hand change.
    fn send_changes(&mut self, changes: Vec<Json>, outcome: ChangeOutcome, cx: &mut Context<Self>) {
        let origin = Origin::List {
            list: self.list_id.clone().unwrap_or_default(),
        };
        let Some(asked) = self
            .store
            .as_ref()
            .and_then(|store| store.read(cx).change(origin, changes, cx))
        else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |this, cx| this.change_finished(result, outcome, cx))
                .ok();
        })
        .detach();
    }

    /// Takes how one hand change from the list went.
    fn change_finished(
        &mut self,
        result: anyhow::Result<blank_protocol::Changed>,
        outcome: ChangeOutcome,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(changed) if changed.done => {
                tracing::info!(rows = outcome.rows(), "a list change was done");
                if let ChangeOutcome::DeleteSelection { .. } | ChangeOutcome::SetSelection { .. } =
                    outcome
                {
                    self.clear_selection(cx);
                }
                self.tell(outcome.done_words(), ToastTone::Good, changed.change, cx);
            }
            Ok(changed) => {
                tracing::info!("a list change was refused");
                if matches!(outcome, ChangeOutcome::MoveItem) {
                    self.restore_week_items(cx);
                }
                self.tell(
                    outcome.refused_words(changed.refusal),
                    ToastTone::Bad,
                    None,
                    cx,
                );
            }
            Err(_) => {
                tracing::warn!("a list change did not go through");
                if matches!(outcome, ChangeOutcome::MoveItem) {
                    self.restore_week_items(cx);
                }
                self.tell(outcome.failed_words(), ToastTone::Bad, None, cx);
            }
        }
    }

    /// Draws one row of the list, with its cells and whatever a person may do to it.
    fn render_row(
        &self,
        row_index: usize,
        snap: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let Some(page) = self.page.as_ref() else {
            return div().into_any_element();
        };
        let key_hash = self
            .rows_motion
            .keyed
            .then(|| page.row_keys.get(row_index).and_then(row_key_hash))
            .flatten();
        let row_id: ElementId = match key_hash {
            Some(hash) => ("list-row-key", hash).into(),
            None => ("list-row", row_index).into(),
        };
        let list_width = self.list_room_width(window);
        let geometry = self.table_geometry(page, list_width);
        let room_width = list_width - COLUMNS_EDGE;
        let offset_x = if geometry.sideways {
            self.sideways_handle().offset().x
        } else {
            px(0.0)
        };
        let row = &page.rows[row_index];
        let can_delete = page.edit.as_ref().is_some_and(|edit| edit.can_delete);
        let has_selection = !self.selected.is_empty();
        let show_tick = page.edit.is_some()
            && (has_selection
                || self.hovered_row == Some(row_index)
                || self.cursor == Some(row_index));
        let tick =
            show_tick.then(|| self.ensure_tick_box(row_index, self.row_selected(row_index), cx));
        let menu_open = self
            .row_menus
            .borrow()
            .get(&row_index)
            .is_some_and(|entry| entry.menu.read(cx).is_open());
        let show_menu = (can_delete || whom_of(page, row_index).is_some())
            && (self.hovered_row == Some(row_index) || self.cursor == Some(row_index) || menu_open);
        let menu = show_menu.then(|| self.ensure_row_menu(row_index, cx));
        let picked = self.picked_row == Some(row_index);
        let active = self.cursor == Some(row_index) || menu_open || picked;
        let ticked = self.row_selected(row_index);
        let next_active = row_index + 1 < page.rows.len()
            && (self.cursor == Some(row_index + 1)
                || self.picked_row == Some(row_index + 1)
                || self
                    .row_menus
                    .borrow()
                    .get(&(row_index + 1))
                    .is_some_and(|entry| entry.menu.read(cx).is_open()));
        let last = row_index + 1 >= page.rows.len();
        let line = !last && !active && !next_active;
        let mut element = div()
            .id(row_id)
            .relative()
            .w(px(geometry.table_width))
            .flex()
            .items_center()
            .gap(px(COLUMN_GAP))
            .h(px(sizes::ROW_HEIGHT))
            .pl(px(ROW_EDGE))
            .pr(px(COLUMNS_EDGE))
            .when(line, |this| {
                this.border_b_1().border_color(if ticked {
                    colors.pick_line
                } else {
                    colors.line
                })
            })
            .text_body()
            .text_color(colors.ink);
        element = if active {
            element.bg(colors.pick).rounded(px(sizes::CORNER_CONTROL))
        } else if ticked {
            element.bg(colors.pick)
        } else {
            element.hover(move |style| style.bg(colors.hover))
        };
        if self
            .name_column
            .and_then(|column| page.opens(row_index, column))
            .is_some()
        {
            element = element
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.open_row(row_index, cx)));
        }
        let mut sideways_cells = geometry.sideways.then(|| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(offset_x)
                .w(px(geometry.table_width))
                .flex()
                .items_center()
                .gap(px(COLUMN_GAP))
                .pl(px(ROW_EDGE))
                .pr(px(COLUMNS_EDGE))
        });
        for (index, column) in page.columns.iter().enumerate() {
            let room = self.rooms[index];
            let is_name = self.name_column == Some(index);
            let side = column_side(column);
            let value = row.get(index).and_then(|cell| cell.as_deref());
            let file_field = page
                .edit
                .as_ref()
                .and_then(|edit| edit.fields.get(index))
                .and_then(|field| field.as_ref())
                .is_some_and(|spec| spec.kind == FieldKind::File);
            let text = if file_field {
                crate::file_field::file_name(value.unwrap_or_default())
            } else {
                shown_text(column.kind, value)
            };
            let shift = self.columns_motion.offset(&column.name);
            let mut row_cell = cell(room, side, geometry.cell_width(index))
                .relative()
                .left(px(shift));
            if is_name {
                row_cell = row_cell.text_name().text_color(colors.ink);
            } else if column.kind == ColumnKind::Number {
                row_cell = row_cell.text_color(colors.ink);
            } else if matches!(column.kind, ColumnKind::Date | ColumnKind::Flag) {
                row_cell = row_cell.text_color(colors.soft);
            }
            let cell = if !is_name && let Some(at) = page.opens(row_index, index) {
                row_cell = row_cell.flex();
                row_cell = match side {
                    Side::Left => row_cell.justify_start(),
                    Side::Right => row_cell.justify_end(),
                    Side::Center => row_cell.justify_center(),
                };
                row_cell.child(
                    div()
                        .id(("list-cell", index))
                        .min_w_0()
                        .truncate()
                        .cursor_pointer()
                        .hover(|style| style.underline())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if this.picked_row != Some(row_index) {
                                this.picked_row = Some(row_index);
                                cx.notify();
                            }
                            cx.emit(ListEvent::Opened(at.clone()));
                        }))
                        .child(text),
                )
            } else {
                row_cell.child(text)
            };
            let generation = key_hash
                .and_then(|hash| self.rows_motion.changed.get(&(hash, index)))
                .map(|(generation, _)| *generation);
            let cell: AnyElement = match generation {
                Some(generation) => motion::Appear::new(("list-cell-appear", generation), cell)
                    .duration(motion::QUICK)
                    .into_any_element(),
                None => cell.into_any_element(),
            };
            if let Some(cells) = sideways_cells.take() {
                sideways_cells = Some(cells.child(cell));
            } else {
                element = element.child(cell);
            }
        }
        if let Some(cells) = sideways_cells {
            element = element.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(-offset_x)
                    .w(px(room_width))
                    .overflow_hidden()
                    .child(cells),
            );
        }
        if let Some(tick) = tick {
            element = element.child(
                div()
                    .id(("list-row-tick", row_index))
                    .absolute()
                    .left(px(0.0))
                    .top(px((sizes::ROW_HEIGHT - 24.0) / 2.0))
                    .w(px(24.0))
                    .h(px(24.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                    .child(tick),
            );
        }
        if let Some(menu) = menu {
            if self.open_menu_row.get() == Some(row_index) {
                self.open_menu_row.set(None);
                let handle = menu.focus_handle(cx);
                window.defer(cx, move |window, cx| {
                    handle.focus(window, cx);
                    handle.dispatch_action(&blank_ui::row_menu::Activate, window, cx);
                });
            }
            element = element.child(
                div()
                    .absolute()
                    .right(px(0.0))
                    .top(px((sizes::ROW_HEIGHT - 28.0) / 2.0))
                    .w(px(28.0))
                    .h(px(28.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(menu),
            );
        }
        if let Some(hash) = key_hash {
            let entering = self.rows_motion.entering.contains_key(&hash);
            let content: AnyElement = if entering {
                let lit = motion::Lit::new(("list-row-lit", hash), colors.wait_fill, element);
                motion::Appear::new(("list-row-appear", hash), div().child(lit))
                    .duration(motion::QUICK)
                    .into_any_element()
            } else {
                element.into_any_element()
            };
            let mut glided = self
                .rows_motion
                .space
                .glide(("list-row-glide", hash), content)
                .ground(colors.bg)
                .skip(snap);
            if self.rows_motion.on_top.contains_key(&hash) {
                glided = glided.on_top(true);
            }
            glided.into_any_element()
        } else {
            element.into_any_element()
        }
    }
}

/// Where a column's content sits across it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Left,
    Right,
    Center,
}

/// Where a column's content sits: the AI's choice, or numbers right and the rest left.
pub(super) fn column_side(column: &ListColumn) -> Side {
    match column.align.as_deref() {
        Some("right") => Side::Right,
        Some("center") => Side::Center,
        Some("left") => Side::Left,
        _ if column.kind == ColumnKind::Number => Side::Right,
        _ => Side::Left,
    }
}

/// How far a scroll event moves a table sideways, if it does. A sideways swipe moves it
/// by its sideways part; the wheel with Shift held moves it by its wheel's part.
fn sideways_delta(delta: Point<Pixels>, shift: bool, plain_horizontal: bool) -> Option<Pixels> {
    if shift {
        if delta.x != px(0.0) {
            Some(delta.x)
        } else if delta.y != px(0.0) {
            Some(delta.y)
        } else {
            None
        }
    } else if plain_horizontal && delta.x != px(0.0) {
        Some(delta.x)
    } else {
        None
    }
}

/// Watches the pointer scrolling over `bounds` and moves `handle` sideways by the amount
/// `sideways_delta` gives. It catches the event before the area under it scrolls.
fn sideways_scroll_area(
    handle: ScrollHandle,
    plain_horizontal: bool,
    room: Option<(Rc<StateCell<f32>>, WeakEntity<ListView>)>,
) -> AnyElement {
    canvas(
        move |bounds, _, cx| {
            if let Some((width, entity)) = room {
                let measured = f32::from(bounds.size.width);
                if (width.get() - measured).abs() > 0.5 {
                    width.set(measured);
                    cx.defer(move |cx| {
                        let _ = entity.update(cx, |_, cx| cx.notify());
                    });
                }
            }
        },
        move |bounds, _, window, _cx| {
            let current_view = window.current_view();
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || !bounds.contains(&event.position) {
                    return;
                }
                let delta = event.delta.pixel_delta(window.line_height());
                let Some(delta) = sideways_delta(delta, event.modifiers.shift, plain_horizontal)
                else {
                    return;
                };
                let max = handle.max_offset().x;
                if max > px(0.0) {
                    let offset = handle.offset();
                    let x = (offset.x + delta).clamp(-max, px(0.0));
                    if x != offset.x {
                        handle.set_offset(point(x, offset.y));
                        cx.notify(current_view);
                    }
                }
                cx.stop_propagation();
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// The least width a column may have and still be read, in pixels, when its longest text has
/// `longest` characters.
fn column_least(room: ColumnRoom, longest: usize, is_name: bool) -> f32 {
    let least = match room {
        ColumnRoom::Fixed(chars) => chars as f32 * 8.0 + 8.0,
        ColumnRoom::Pixels(width) => width,
        ColumnRoom::Share(_) => (longest.max(6) as f32 * 7.0 + 12.0).min(160.0),
    };
    if is_name { least.max(120.0) } else { least }
}

/// How wide a cell is: at least `least`, and not more when the table stands sideways.
#[derive(Clone, Copy)]
struct CellWidth {
    least: f32,
    sideways: bool,
}

/// The width of the whole table and of each of its columns for this window.
struct TableGeometry {
    least: Vec<f32>,
    table_width: f32,
    sideways: bool,
}

impl TableGeometry {
    fn cell_width(&self, index: usize) -> CellWidth {
        CellWidth {
            least: self.least.get(index).copied().unwrap_or(0.0),
            sideways: self.sideways,
        }
    }
}

impl ListView {
    /// The least width of one of the list's columns, in pixels.
    fn least_of(&self, index: usize) -> f32 {
        let room = self.rooms.get(index).copied();
        let longest = self.longest.get(index).copied().unwrap_or(0);
        column_least(
            room.unwrap_or(ColumnRoom::Share(1.0)),
            longest,
            self.name_column == Some(index),
        )
    }

    /// Works out how wide the table and each column are across this window.
    fn table_geometry(&self, page: &ListPage, viewport_width: f32) -> TableGeometry {
        let least: Vec<f32> = page
            .columns
            .iter()
            .enumerate()
            .map(|(index, _)| self.least_of(index))
            .collect();
        let count = least.len();
        let gaps = COLUMN_GAP * count.saturating_sub(1) as f32;
        let overhead = ROW_EDGE + COLUMNS_EDGE + gaps;
        let sum: f32 = least.iter().sum();
        let sideways = count > 0 && sum > (viewport_width - overhead).max(0.0);
        let table_width = if sideways {
            sum + overhead
        } else {
            viewport_width
        };
        TableGeometry {
            least,
            table_width,
            sideways,
        }
    }

    /// How wide the list's room is: the width it was last drawn at, or its measured room
    /// before the first drawing.
    fn list_room_width(&self, window: &Window) -> f32 {
        let width = self.room_width.get();
        if width > 0.0 {
            width
        } else {
            self.room.width(window)
        }
    }

    /// The handle that follows the table sideways while it scrolls. The rows use their own
    /// handle, and the new-row form's rows use its handle.
    fn sideways_handle(&self) -> ScrollHandle {
        if self.form.is_some() {
            self.form_scroll.clone()
        } else {
            self.scroll.0.borrow().base_handle.clone()
        }
    }

    /// Follows the table's sideways place in the room handle the scrollbar reads.
    fn sync_room_scroll(&self, scroll: &ScrollHandle, table_width: f32, viewport_width: f32) {
        let max = (table_width - viewport_width).max(0.0);
        let last = self.room_scroll_at.get();
        let table_offset = scroll.offset();
        let room_offset = self.room_scroll.offset();
        let table_x = table_offset.x;
        let room_x = room_offset.x;
        let x = if table_x != last {
            table_x
        } else if room_x != last {
            room_x
        } else {
            table_x
        };
        let x = x.clamp(px(-max), px(0.0));
        if table_x != x {
            scroll.set_offset(point(x, table_offset.y));
        }
        if room_x != x {
            self.room_scroll.set_offset(point(x, room_offset.y));
        }
        self.room_scroll_at.set(x);
    }

    /// A zero-height scroll area as wide as the table's room, so the room handle knows
    /// the scrollbar's length and the thumb's share of it.
    fn room_scroll_probe(&self, geometry: &TableGeometry, room_width: f32) -> AnyElement {
        div()
            .id("list-room-scroll")
            .flex()
            .flex_none()
            .w(px(room_width))
            .h(px(0.0))
            .overflow_x_scroll()
            .track_scroll(&self.room_scroll)
            .child(
                div()
                    .flex_none()
                    .w(px(geometry.table_width - COLUMNS_EDGE))
                    .h(px(0.0)),
            )
            .into_any_element()
    }

    /// The scrollbar under the rows, as wide as the table's room when it stands sideways.
    fn rows_scrollbar(&self, scroll: &ScrollHandle, room_width: Option<f32>) -> AnyElement {
        let bar = Scrollbar::horizontal("list-rows-scrollbar", scroll);
        if let Some(width) = room_width {
            div()
                .flex()
                .flex_none()
                .w(px(width))
                .child(bar)
                .into_any_element()
        } else {
            bar.into_any_element()
        }
    }
}

fn cell(room: ColumnRoom, side: Side, width: CellWidth) -> Div {
    let cell = div().min_w(px(width.least)).truncate();
    let cell = if width.sideways {
        cell.flex_none().w(px(width.least))
    } else {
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
    };
    match side {
        Side::Left => cell.text_left(),
        Side::Right => cell.text_right(),
        Side::Center => cell.text_center(),
    }
}

impl ListView {
    /// Draws a column's name in the header row: a click on it sorts the list by that column.
    fn sort_name(&self, index: usize, column: &ListColumn, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let sort = self.current_choices().sort;
        let side = column_side(column);
        let sorted = sort.as_ref().is_some_and(|sort| sort.column == column.name);
        let descending = sorted && sort.as_ref().is_some_and(|sort| sort.descending);
        let name_text = div().min_w_0().truncate().child(column.label.clone());
        let arrow = sorted.then(|| {
            svg()
                .data(if descending {
                    icons::ARROW_DOWN
                } else {
                    icons::ARROW_UP
                })
                .flex_none()
                .size(px(8.0))
                .text_color(colors.soft)
        });
        let mut name = div()
            .id(("list-sort", index))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .min_w_0()
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .text_color(if sorted { colors.ink } else { colors.soft })
            .hover(move |style| style.text_color(colors.ink))
            .focus(move |style| style.text_color(colors.ink))
            .on_click(cx.listener({
                let column = column.name.clone();
                move |this, _, _, cx| this.cycle_sort(&column, cx)
            }))
            .on_action(cx.listener({
                let column = column.name.clone();
                move |this, _: &OpenRow, _, cx| this.cycle_sort(&column, cx)
            }));
        match side {
            Side::Right => {
                name = name.w_full().justify_end();
                if let Some(arrow) = arrow {
                    name = name.child(arrow);
                }
                name = name.child(name_text);
            }
            Side::Center => {
                name = name.w_full().justify_center();
                name = name.child(name_text);
                if let Some(arrow) = arrow {
                    name = name.child(arrow);
                }
            }
            Side::Left => {
                name = name.child(name_text);
                if let Some(arrow) = arrow {
                    name = name.child(arrow);
                }
            }
        }
        name.into_any_element()
    }
}

impl Render for ListView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let now = cx.background_executor().now();
        self.rows_motion.prune(now);
        let snap = std::mem::take(&mut self.rows_motion.snap);
        let mut root = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .size_full()
            .child(self.room.probe(cx.entity().downgrade()));
        let viewport_width = self.room.width(window);
        if let Some(strip) = list_tiles::tiles_strip(&self.tiles, viewport_width, cx) {
            root = root.child(strip);
        }
        let mut filter_row = self.filter_row(window, cx);

        if let Some(problem) = self.problem.as_ref() {
            if let Some(row) = filter_row.take() {
                root = root.child(row);
            }
            return root.child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .pt(px(14.0))
                    .px(px(ROW_EDGE))
                    .pb(px(18.0))
                    .border_t_1()
                    .border_color(colors.line)
                    .child(
                        div()
                            .flex_none()
                            .mt(px(4.0))
                            .child(Mark::new(MarkKind::Fail)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                div()
                                    .text_body()
                                    .text_color(colors.bad)
                                    .child("Blank could not read this list. Nothing was changed."),
                            )
                            .child(
                                div()
                                    .mt(px(2.0))
                                    .text_meta()
                                    .text_color(colors.soft)
                                    .child(problem.clone()),
                            ),
                    ),
            );
        }

        if self.selected.is_empty() {
            if self.selection_leave.is_open() {
                self.selection_leave.close(cx);
            }
            self.selection_bar = None;
            self.selection_events = None;
        } else {
            let can_delete = self
                .page
                .as_ref()
                .and_then(|page| page.edit.as_ref())
                .is_some_and(|edit| edit.can_delete);
            if self.selection_bar.is_none() {
                let count = self.selected.len();
                let table = self
                    .page
                    .as_ref()
                    .and_then(|page| page.edit.as_ref())
                    .map(|edit| edit.table.clone())
                    .unwrap_or_default();
                let fields = self.selection_fields();
                let origin = Origin::List {
                    list: self.list_id.clone().unwrap_or_default(),
                };
                let store = self.store.clone();
                let target = SelectionTarget {
                    origin,
                    table,
                    store,
                };
                let bar =
                    cx.new(|cx| SelectionBar::new(window, count, can_delete, fields, target, cx));
                let events =
                    cx.subscribe(&bar, |this, _, event: &SelectionEvent, cx| match event {
                        SelectionEvent::Set { column, value } => {
                            this.set_selected_value(column.clone(), value.clone(), cx);
                        }
                        SelectionEvent::Delete => this.delete_selected(cx),
                        SelectionEvent::Dismiss => {
                            this.dismiss(cx);
                        }
                    });
                self.selection_bar = Some(bar);
                self.selection_events = Some(events);
            }
            if let Some(bar) = self.selection_bar.clone() {
                let count = self.selected.len();
                if bar.read(cx).count() != count {
                    bar.update(cx, |bar, cx| bar.set_count(count, cx));
                }
                self.selection_leave.show(bar);
            }
        }
        if let Some(view) =
            self.selection_leave
                .draw("list-selection-leave", motion::Side::Above, |bar, _open| {
                    div().flex_none().child(
                        motion::Appear::new("list-selection-appear", div().child(bar.clone()))
                            .from(motion::Side::Above)
                            .distance(8.0)
                            .duration(motion::OPEN),
                    )
                })
        {
            root = root.child(view);
        }

        if let Some(row) = filter_row.take() {
            root = root.child(row);
        }

        let choices = self.current_choices();
        let finding = choices.is_finding();
        let board_shown = self.shows_board();
        let calendar_shown = self.shows_calendar();
        let timeline_shown = self.shows_timeline();
        let rows_view_hidden = board_shown || calendar_shown || timeline_shown;
        let list_width = self.list_room_width(window);
        let mut page_line = if rows_view_hidden {
            None
        } else {
            self.page_line(list_width, window, cx)
        };
        let Some(page) = self.page.as_ref() else {
            return root;
        };
        let geometry = self.table_geometry(page, list_width);
        if let Some(form) = &self.form {
            form.update(cx, |form, _| form.set_list_width(list_width));
        }
        let column_names: Vec<String> = page
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let column_x = column_positions(page, &geometry, list_width, &self.rooms);
        if self.columns_motion.update(
            &column_names,
            &column_x,
            list_width,
            now,
            cx.reduce_motion(),
        ) {
            window.request_animation_frame();
        }
        let room_width = list_width - COLUMNS_EDGE;
        let rows_empty = page.rows.is_empty();
        let base_scroll = self.scroll.0.borrow().base_handle.clone();
        let table_scroll = if rows_empty {
            base_scroll.clone()
        } else {
            self.sideways_handle()
        };
        let header_scroll = table_scroll.clone();
        if !rows_view_hidden && geometry.sideways {
            self.sync_room_scroll(&table_scroll, geometry.table_width, list_width);
            root = root.child(self.room_scroll_probe(&geometry, room_width));
        }
        let bar_scroll = if geometry.sideways {
            self.room_scroll.clone()
        } else {
            table_scroll.clone()
        };
        let bar_room = geometry.sideways.then_some(room_width);
        let offset_x = if geometry.sideways && !rows_empty {
            header_scroll.offset().x
        } else {
            px(0.0)
        };
        let mut header_row = div()
            .flex()
            .items_center()
            .gap(px(COLUMN_GAP))
            .h_full()
            .w(px(geometry.table_width))
            .pl(px(ROW_EDGE))
            .pr(px(COLUMNS_EDGE))
            .when(offset_x != px(0.0), |row| row.relative().left(offset_x));
        for (index, column) in page.columns.iter().enumerate() {
            header_row = header_row.child(self.column_header_cell(
                index,
                column,
                geometry.cell_width(index),
                window,
                cx,
            ));
        }
        let header_cells = if rows_empty {
            div()
                .id("list-header-scroll")
                .w_full()
                .h_full()
                .overflow_x_scroll()
                .overflow_y_scroll()
                .track_scroll(&header_scroll)
                .child(header_row)
                .into_any_element()
        } else {
            header_row.into_any_element()
        };
        let header = div()
            .relative()
            .flex_none()
            .h(px(sizes::CONTROL_HEIGHT))
            .w_full()
            .overflow_hidden()
            .border_b_1()
            .border_color(colors.edge)
            .text_meta()
            .text_color(colors.soft)
            .child(header_cells)
            .child(
                div()
                    .absolute()
                    .right_0()
                    .top_0()
                    .h_full()
                    .w(px(COLUMNS_EDGE))
                    .flex()
                    .items_center()
                    .justify_end()
                    .pr(px(ROW_EDGE))
                    .bg(colors.bg)
                    .child(self.columns_action(window, cx)),
            )
            .child(sideways_scroll_area(
                header_scroll,
                true,
                Some((self.room_width.clone(), cx.entity().downgrade())),
            ));
        let header = self.with_add_column_form(header);
        let header = if rows_view_hidden {
            div().into_any_element()
        } else {
            header.into_any_element()
        };

        let can_add = page.edit.as_ref().is_some_and(|edit| edit.can_add);
        if page.rows.is_empty() && !timeline_shown {
            if finding {
                let body = div().flex().flex_col().flex_1().min_h_0().child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .pt(px(14.0))
                        .px(px(ROW_EDGE))
                        .text_body()
                        .child(div().text_color(colors.soft).child("Nothing matches."))
                        .child(Button::new("list-nothing-clear", "Clear").text().on_click(
                            cx.listener(|this, _, _, cx| this.clear_search_and_filters(cx)),
                        )),
                );
                let bar = if rows_view_hidden {
                    div().into_any_element()
                } else {
                    self.rows_scrollbar(&bar_scroll, bar_room)
                };
                if let Some(form) = self.form.clone() {
                    return root
                        .child(header)
                        .child(bar)
                        .child(
                            div()
                                .id("list-nothing-form")
                                .flex_none()
                                .mx(px(PAGE_EDGE - 6.0))
                                .mt(px(8.0))
                                .mb(px(7.0))
                                .child(
                                    motion::Appear::new("list-form-appear", div().child(form))
                                        .from(motion::Side::Above)
                                        .distance(6.0)
                                        .duration(motion::OPEN),
                                ),
                        )
                        .child(body);
                }
                return root.child(header).child(bar).child(body);
            }
            let bar = if rows_view_hidden {
                div().into_any_element()
            } else {
                self.rows_scrollbar(&bar_scroll, bar_room)
            };
            if let Some(form) = self.form.clone() {
                return root.child(header).child(bar).child(
                    div()
                        .id("list-empty-form")
                        .flex_none()
                        .mx(px(PAGE_EDGE - 6.0))
                        .mt(px(8.0))
                        .mb(px(7.0))
                        .child(
                            motion::Appear::new("list-form-appear", div().child(form))
                                .from(motion::Side::Above)
                                .distance(6.0)
                                .duration(motion::OPEN),
                        ),
                );
            }
            if can_add {
                let list = cx.entity();
                return root.child(header).child(bar).child(
                    div().flex().flex_col().flex_1().min_h_0().child(
                        EmptyState::new("list-empty", "This list is empty.")
                            .hint("Add the first row by hand, or ask for it in the bar below.")
                            .action("New row", move |_, window, cx| {
                                list.update(cx, |list, cx| list.open_new_row(window, cx));
                            }),
                    ),
                );
            }
            return root.child(header).child(bar).child(
                div()
                    .pt(px(14.0))
                    .px(px(ROW_EDGE))
                    .pb(px(18.0))
                    .text_body()
                    .text_color(colors.soft)
                    .child("This list is empty."),
            );
        }

        if board_shown {
            return root.child(self.render_board_body(cx));
        }
        if calendar_shown {
            return root.child(self.render_calendar_body(window, cx));
        }
        if timeline_shown {
            return root.child(self.render_timeline_body(cx));
        }

        if let Some(form) = self.form.clone() {
            let count = page.rows.len();
            let mut rows = div()
                .flex()
                .flex_col()
                .flex_none()
                .w(px(geometry.table_width));
            for row_index in 0..count {
                rows = rows.child(self.render_row(row_index, snap, window, cx));
            }
            let scroll = self.form_scroll.clone();
            let scroll_offset = scroll.offset();
            let form_block = div()
                .flex_none()
                .mx(px(PAGE_EDGE - 6.0))
                .mt(px(8.0))
                .mb(px(7.0))
                .child(
                    motion::Appear::new("list-form-appear", div().child(form))
                        .from(motion::Side::Above)
                        .distance(6.0)
                        .duration(motion::OPEN),
                );
            let body = div()
                .id("list-rows")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .overflow_x_scroll()
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .child(rows);
            let tracker = self.pointer_tracker(cx);
            let inner = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(form_block)
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .child(body)
                        .child(tracker)
                        .child(sideways_scroll_area(scroll.clone(), false, None)),
                );
            let framed = self.rows_motion.space.frame(scroll_offset, inner);
            return root
                .child(header)
                .child(framed)
                .child(self.rows_scrollbar(&bar_scroll, bar_room))
                .when_some(page_line.take(), |root, line| root.child(line));
        }
        let row_count = page.rows.len() + usize::from(can_add);
        let rows = uniform_list(
            "list-rows",
            row_count,
            cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                let colors = cx.theme().colors;
                let Some(page) = this.page.as_ref() else {
                    return Vec::new();
                };
                let rows_read = page.rows.len();
                let list_width = this.list_room_width(window);
                let geometry = this.table_geometry(page, list_width);
                let room_width = list_width - COLUMNS_EDGE;
                let offset_x = if geometry.sideways {
                    this.sideways_handle().offset().x
                } else {
                    px(0.0)
                };
                range
                    .map(|row_index| {
                        if row_index >= rows_read {
                            let focus = this.new_row_focus.clone().unwrap_or_else(|| {
                                let handle = cx.focus_handle().tab_stop(true);
                                this.new_row_focus = Some(handle.clone());
                                handle
                            });
                            let mut new_row = div()
                                .id("list-new-row")
                                .h(px(sizes::ROW_HEIGHT))
                                .text_body()
                                .text_color(colors.soft)
                                .cursor_pointer()
                                .track_focus(&focus)
                                .hover(move |style| style.bg(colors.hover).text_color(colors.ink))
                                .on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.open_new_row(window, cx)
                                    }),
                                )
                                .on_action(cx.listener(|this, _: &OpenRow, window, cx| {
                                    this.open_new_row(window, cx)
                                }));
                            if geometry.sideways {
                                new_row = new_row.relative().w(px(geometry.table_width)).child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left(-offset_x)
                                        .w(px(room_width))
                                        .h(px(sizes::ROW_HEIGHT))
                                        .flex()
                                        .items_center()
                                        .px(px(ROW_EDGE))
                                        .child("New row"),
                                );
                            } else {
                                new_row = new_row
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .px(px(ROW_EDGE))
                                    .child("New row");
                            }
                            return new_row.into_any_element();
                        }
                        this.render_row(row_index, snap, window, cx)
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0()
        .min_w_0();

        let tracker = self.pointer_tracker(cx);
        let scroll = self.scroll.0.borrow().base_handle.clone();
        let offset = scroll.offset();
        let mut inner = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(rows);
        // A list not drawn yet does not know its sight, so nothing lies beyond it.
        let sight = scroll.bounds().size.height;
        if self.rows_motion.keyed && self.rows_motion.gliding(now) && sight > px(0.0) {
            let rows_read = page.rows.len();
            let visible = visible_rows(row_count, offset.y, sight);
            let above_end = visible.start.min(rows_read);
            let above_start = above_end.saturating_sub(2);
            let below_start = visible.end.min(rows_read);
            let below_end = (visible.end + 2).min(rows_read);
            let mut layer = div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .overflow_hidden();
            for index in (above_start..above_end).chain(below_start..below_end) {
                let row = self.render_row(index, false, window, cx);
                let top = px(index as f32 * sizes::ROW_HEIGHT + f32::from(offset.y));
                layer = layer.child(div().absolute().left(offset.x).top(top).child(row));
            }
            inner = inner.child(RowNamespace { child: Some(layer) });
        }
        let rows = self.rows_motion.space.frame(offset, inner);
        root.child(header)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(rows)
                    .child(tracker)
                    .child(sideways_scroll_area(scroll.clone(), false, None)),
            )
            .child(self.rows_scrollbar(&bar_scroll, bar_room))
            .when_some(page_line, |root, line| root.child(line))
    }
}
