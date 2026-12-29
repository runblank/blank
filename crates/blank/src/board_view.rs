//! One board block: its columns of cards, shown side by side.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    hash::{Hash, Hasher},
    mem,
    rc::Rc,
    time::Duration,
};

use blank_core::{BOARD_CARDS, Block, BoardCard, BoardColumn, BoardMove, SheetRef};
use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::{
    EmptyState, RowMenu, RowMenuEvent, RowMenuItem, Scrollbar, TextStyles, UI_FONT, icons, motion,
    sizes, ui_font_features,
};
use gpui::{
    AnyElement, App, Bounds, BoxShadow, ClickEvent, Context, CursorStyle, DispatchPhase, Div,
    DragMoveEvent, Entity, EntityId, EventEmitter, FocusHandle, Focusable, Hsla, IntoElement,
    KeyBinding, KeyDownEvent, MouseButton, MouseUpEvent, Pixels, Point, Render, ScrollHandle,
    Subscription, Task, Window, actions, canvas, div, point, prelude::*, px, relative, svg,
};

actions!(
    board_view,
    [
        MoveDown,
        MoveUp,
        MoveLeft,
        MoveRight,
        MoveToFirst,
        MoveToLast,
        Open,
        Menu
    ]
);

/// What a person did on a board.
#[derive(Clone, PartialEq, Eq)]
pub enum BoardEvent {
    /// A card that opens a sheet was clicked or opened from the keys.
    Opened(SheetRef),
    /// A card was asked to move to another column.
    Moved {
        /// The card that was asked to move. Its `row` is the key of its table row.
        card: Box<BoardCard>,
        /// The table behind the cards.
        table: String,
        /// The column of the table that holds the value.
        column: String,
        /// The value of the column the card goes to.
        value: String,
    },
    /// A column's button under its cards was clicked to read more of its cards.
    ShowMore {
        /// The column's value, as the board's block gives it.
        value: String,
    },
}

/// How wide one column is when the board has room for every column at its smallest.
const MIN_COLUMN_WIDTH: f32 = 240.0;
/// How wide one column is at its widest.
const MAX_COLUMN_WIDTH: f32 = 320.0;
/// The gap between cards in a column.
const CARD_GAP: f32 = 7.0;
/// How close to a board's side a dragged card scrolls the board.
const EDGE_ZONE: f32 = 48.0;
/// How far the board scrolls each tick at its side, at sixty ticks a second.
const EDGE_STEP: f32 = 9.6;

/// A card's move menu from the board shown before, kept when the card is still there
/// with the same columns to move to.
struct OldMenu {
    /// The card the menu belonged to.
    card: BoardCard,
    /// The names and values of the columns it moves to.
    targets: Vec<(String, String)>,
    /// The menu itself.
    menu: Entity<RowMenu>,
    /// Keeps the menu's taken items connected.
    subscription: Subscription,
}

/// Where the keys are on the board: which column and how far down it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spot {
    /// The column's place in the board's order.
    column: usize,
    /// The card's place in the column.
    card: usize,
}

/// The spot the keys start on when they are on no card: the first card of the first column
/// that has cards.
fn first_spot(columns: &[BoardColumn]) -> Option<Spot> {
    let column = columns.iter().position(|column| !column.cards.is_empty())?;
    Some(Spot { column, card: 0 })
}

/// `spot` brought onto a card that is there: its own card, or the column's last card
/// when the column has fewer now. `None` when the column has gone or has no cards.
fn clamp_spot(columns: &[BoardColumn], spot: Spot) -> Option<Spot> {
    let column = columns.get(spot.column)?;
    if column.cards.is_empty() {
        return None;
    }
    Some(Spot {
        column: spot.column,
        card: spot.card.min(column.cards.len() - 1),
    })
}

/// The spot Down goes to: the next card down, stopping at the column's last card.
fn step_down(columns: &[BoardColumn], cursor: Option<Spot>) -> Option<Spot> {
    let Some(spot) = cursor.and_then(|spot| clamp_spot(columns, spot)) else {
        return first_spot(columns);
    };
    let last = columns[spot.column].cards.len() - 1;
    Some(Spot {
        column: spot.column,
        card: (spot.card + 1).min(last),
    })
}

/// The spot Up goes to: the card before, stopping at the column's first card.
fn step_up(columns: &[BoardColumn], cursor: Option<Spot>) -> Option<Spot> {
    let Some(spot) = cursor.and_then(|spot| clamp_spot(columns, spot)) else {
        return first_spot(columns);
    };
    Some(Spot {
        column: spot.column,
        card: spot.card.saturating_sub(1),
    })
}

/// The spot Home goes to: the first card of the column.
fn step_first(columns: &[BoardColumn], cursor: Option<Spot>) -> Option<Spot> {
    let Some(spot) = cursor.and_then(|spot| clamp_spot(columns, spot)) else {
        return first_spot(columns);
    };
    Some(Spot {
        column: spot.column,
        card: 0,
    })
}

/// The spot End goes to: the last card of the column.
fn step_last(columns: &[BoardColumn], cursor: Option<Spot>) -> Option<Spot> {
    let Some(spot) = cursor.and_then(|spot| clamp_spot(columns, spot)) else {
        return first_spot(columns);
    };
    Some(Spot {
        column: spot.column,
        card: columns[spot.column].cards.len() - 1,
    })
}

/// The spot Left or Right goes to: the nearest column that way that has cards, onto the
/// card at the same place or its last card when it has fewer, stopping at the ends.
fn step_sideways(columns: &[BoardColumn], cursor: Option<Spot>, right: bool) -> Option<Spot> {
    let Some(spot) = cursor.and_then(|spot| clamp_spot(columns, spot)) else {
        return first_spot(columns);
    };
    let mut column = spot.column;
    loop {
        if right {
            if column + 1 >= columns.len() {
                return Some(spot);
            }
            column += 1;
        } else {
            if column == 0 {
                return Some(spot);
            }
            column -= 1;
        }
        let cards = columns[column].cards.len();
        if cards > 0 {
            return Some(Spot {
                column,
                card: spot.card.min(cards - 1),
            });
        }
    }
}

/// Where the keys go when a new board is given: the same card by its `row` key when it is
/// still there, in whichever column it is now; otherwise the nearest card left.
fn carry_cursor(
    old_columns: &[BoardColumn],
    cursor: Option<Spot>,
    columns: &[BoardColumn],
) -> Option<Spot> {
    let old_spot = cursor?;
    let old_card = old_columns
        .get(old_spot.column)
        .and_then(|column| column.cards.get(old_spot.card));
    if let Some(row) = old_card.and_then(|card| card.row.as_ref()) {
        for (column, entry) in columns.iter().enumerate() {
            for (card, candidate) in entry.cards.iter().enumerate() {
                if candidate.row.as_ref() == Some(row) {
                    return Some(Spot { column, card });
                }
            }
        }
    }
    let mut best: Option<((usize, usize, usize), Spot)> = None;
    for (column, entry) in columns.iter().enumerate() {
        if entry.cards.is_empty() {
            continue;
        }
        let card = old_spot.card.min(entry.cards.len() - 1);
        let key = (
            column.abs_diff(old_spot.column),
            card.abs_diff(old_spot.card),
            column,
        );
        if best.is_none_or(|(best_key, _)| key < best_key) {
            best = Some((key, Spot { column, card }));
        }
    }
    best.map(|(_, spot)| spot)
}

/// Each column's scroll handle, kept for a column with the same name when a new board is
/// given. A new column starts at its top.
fn keep_column_scrolls(
    old_columns: &[BoardColumn],
    old_scrolls: &[ScrollHandle],
    columns: &[BoardColumn],
) -> Vec<ScrollHandle> {
    let mut used = vec![false; old_columns.len()];
    let mut scrolls = Vec::with_capacity(columns.len());
    for column in columns {
        let mut kept = None;
        for (index, old) in old_columns.iter().enumerate() {
            if !used[index] && old.name == column.name {
                used[index] = true;
                kept = old_scrolls.get(index).cloned();
                break;
            }
        }
        scrolls.push(kept.unwrap_or_default());
    }
    scrolls
}

/// A count written the way people write it: 1,284.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// One board block: its columns of cards, shown side by side.
pub struct BoardView {
    /// The keyboard's handle on the board.
    focus_handle: FocusHandle,
    /// The board's title.
    title: String,
    /// The columns, in the block's order.
    columns: Vec<BoardColumn>,
    /// How many cards each column holds in all, when read on its own. Empty for a board
    /// given its cards by a page.
    counts: Vec<u64>,
    /// The values of the columns whose next cards are being read.
    loading_more: Vec<String>,
    /// What moving a card does, when a person may move one.
    move_to: Option<BoardMove>,
    /// The width each column takes, when the page's layout gives one.
    column_width: Option<f32>,
    /// The card the keys are on.
    cursor: Option<Spot>,
    /// Where the board is scrolled to sideways.
    board_scroll: ScrollHandle,
    /// Where each column's body is scrolled to downwards.
    column_scrolls: Vec<ScrollHandle>,
    /// Each card's menu of the other columns to move it to, when it has one.
    menus: Vec<Vec<Option<Entity<RowMenu>>>>,
    /// Keeps the menu events connected to this board, by menu entity.
    _menu_subscriptions: Vec<(EntityId, Subscription)>,
    /// Keeps the menu open-state observers connected to this board.
    _menu_observers: Vec<Subscription>,
    /// Whether the current menus still need their open-state observers.
    observe_menus: bool,
    /// Whether the keyboard is on the board or one of its menus.
    keyboard_here: bool,
    /// Keeps the board's focus listeners connected.
    _focus_subscriptions: Vec<Subscription>,
    /// The card being dragged, when one is.
    drag: Option<DragState>,
    /// Keeps the board following a dragged card at a side.
    edge_scroll: Option<Task<()>>,
    /// Where each column stands on screen, last drawn.
    column_bounds: Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>,
    /// The height of each card last measured, by column and card, and the width it was
    /// measured at.
    card_heights: Rc<RefCell<Vec<Vec<Option<Pixels>>>>>,
    /// Set while a fresh card measurement waits to draw the board once more.
    heights_pending: Rc<Cell<bool>>,
    /// The board's width when its cards were last measured.
    measured_width: Rc<Cell<f32>>,
    /// The card a key move or a picture asked to bring into view this frame.
    reveal: Option<Spot>,
    /// The card whose move menu is open.
    open_menu: Option<Spot>,
    /// What the cards are doing as they move between drawings.
    cards_motion: BoardMotion,
    /// The card just dropped on another column, while its change is being saved.
    landing: Option<Landing>,
}

/// A card starting from a point in the window and gliding home.
struct Flight {
    key: u64,
    from: Point<Pixels>,
}

/// A dropped card shown in its new column until the board is read again with it there.
struct Landing {
    card: BoardCard,
    key: u64,
    /// Where the card still is in the cards read before the drop.
    from: Spot,
    /// The column it was dropped on.
    target: usize,
    /// Sends the card home when the change does not come back.
    _wait: Task<()>,
}

/// How long a dropped card stays in its new column without the change coming back.
const LANDING_WAIT: Duration = Duration::from_millis(1500);

/// What the board's cards are doing as they move between drawings.
#[derive(Default)]
struct BoardMotion {
    /// Cards that just appeared, with a number for each appearance.
    entering: HashMap<u64, u64>,
    /// The number the next appearing card gets.
    next: u64,
    /// Whether the next drawing puts every card straight at its place.
    snap: bool,
    /// The card flying home from a dragged place, while it is drawn.
    flying: RefCell<Option<Flight>>,
    /// Where each card was last drawn, by its key.
    places: Rc<RefCell<HashMap<u64, Point<Pixels>>>>,
}

impl BoardMotion {
    /// Notes the cards that are new or changed column in a new board.
    fn show(&mut self, old: &[BoardColumn], new: &[BoardColumn]) {
        if old.is_empty() {
            self.snap = false;
            return;
        }
        let mut before: HashMap<u64, usize> = HashMap::new();
        for (column_index, column) in old.iter().enumerate() {
            for card in &column.cards {
                before.insert(card_key(card), column_index);
            }
        }
        let mut after: HashMap<u64, usize> = HashMap::new();
        let mut total = 0usize;
        let mut fresh = Vec::new();
        let mut changed_columns = Vec::new();
        for (column_index, column) in new.iter().enumerate() {
            for card in &column.cards {
                total += 1;
                let key = card_key(card);
                after.insert(key, column_index);
                match before.get(&key) {
                    Some(&old_column) if old_column != column_index => {
                        fresh.push(key);
                        changed_columns.push(key);
                    }
                    Some(_) => {}
                    None => fresh.push(key),
                }
            }
        }
        if fresh.len() * 2 > total.max(before.len()) && total > 1 {
            self.snap = true;
            self.entering.clear();
            self.flying.borrow_mut().take();
            return;
        }
        self.snap = false;
        self.entering.retain(|key, _| after.contains_key(key));
        let mut flying = self.flying.borrow_mut();
        if let Some(flight) = flying.as_ref()
            && !after.contains_key(&flight.key)
        {
            flying.take();
        }
        for key in changed_columns {
            if flying.is_none()
                && let Some(&from) = self.places.borrow().get(&key)
            {
                *flying = Some(Flight { key, from });
            }
        }
        let flying_key = flying.as_ref().map(|flight| flight.key);
        drop(flying);
        for key in fresh {
            if Some(key) == flying_key {
                self.entering.remove(&key);
                continue;
            }
            self.next = self.next.wrapping_add(1);
            self.entering.insert(key, self.next);
        }
    }

    /// Takes the flight for `key` when this is the card it belongs to.
    fn take_flight(&self, key: u64) -> Option<Point<Pixels>> {
        let mut flying = self.flying.borrow_mut();
        if flying.as_ref().is_some_and(|flight| flight.key == key) {
            flying.take().map(|flight| flight.from)
        } else {
            None
        }
    }

    /// Whether `key` is the card flying home.
    fn is_flying(&self, key: u64) -> bool {
        self.flying
            .borrow()
            .as_ref()
            .is_some_and(|flight| flight.key == key)
    }

    /// Notes the cards added under one column by Show more.
    fn appended(
        &mut self,
        old_keys: &HashMap<u64, usize>,
        columns: &[BoardColumn],
        column_index: usize,
    ) {
        let mut fresh = Vec::new();
        for card in &columns[column_index].cards {
            let key = card_key(card);
            if !old_keys.contains_key(&key) {
                fresh.push(key);
            }
        }
        for key in fresh {
            self.next = self.next.wrapping_add(1);
            self.entering.insert(key, self.next);
        }
    }
}

/// A stable key for one card, from its row when it has one and its words otherwise.
fn card_key(card: &BoardCard) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    if let Some(row) = &card.row {
        0u8.hash(&mut hasher);
        row.to_string().hash(&mut hasher);
    } else {
        1u8.hash(&mut hasher);
        card.name.hash(&mut hasher);
        card.detail.hash(&mut hasher);
        card.amount.hash(&mut hasher);
    }
    hasher.finish()
}

/// How far above and below the columns' view the cards are still drawn.
const CARD_MARGIN: f32 = 160.0;

/// A card being dragged to another column.
#[derive(Clone)]
struct CardDrag {
    /// The card's own spot.
    from: Spot,
    /// The card as the board shows it.
    card: BoardCard,
    /// What moving a card does.
    move_to: BoardMove,
}

/// What a drag in progress knows.
struct DragState {
    /// The card's own spot.
    spot: Spot,
    /// The pointer on the window, last seen.
    pointer: Point<Pixels>,
    /// Where the card was pressed, counted from its top left corner.
    grip: Point<Pixels>,
    /// The column the pointer is over that can take the card, other than its own.
    target: Option<usize>,
    /// Which way the board follows the pointer at its side: -1 left, 1 right, 0 still.
    scroll: i8,
}

/// A copy of a card following the pointer while it is dragged.
struct CardGhost {
    /// The card as the board shows it.
    card: BoardCard,
    /// How wide the card is drawn.
    width: Pixels,
    /// The card's fill.
    background: Hsla,
}

impl Render for CardGhost {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        div()
            .relative()
            .flex()
            .flex_col()
            .w(self.width)
            .rounded(px(6.0))
            .border_1()
            .border_color(colors.edge)
            .bg(self.background)
            .shadow(vec![
                BoxShadow::new(px(0.0), px(7.0), colors.shade).blur_radius(px(20.0)),
            ])
            .font_family(UI_FONT)
            .text_body()
            .font_features(ui_font_features())
            .text_color(colors.ink)
            .child(card_content(&self.card, true, colors))
            .child(
                div()
                    .absolute()
                    .top(px(6.0))
                    .right(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(28.0))
                    .child(
                        svg()
                            .data(icons::ELLIPSIS)
                            .flex_none()
                            .size(px(17.0))
                            .text_color(colors.soft),
                    ),
            )
    }
}

/// The words of one card: its name, then its detail and amount when they are there.
fn card_content(card: &BoardCard, has_menu: bool, colors: ThemeColors) -> Div {
    let mut content = div()
        .flex()
        .flex_col()
        .w_full()
        .px(px(10.0))
        .pt(px(8.0))
        .pb(px(9.0))
        .child(
            div()
                .min_w_0()
                .line_clamp(2)
                .text_ellipsis()
                .text_strong()
                .text_color(colors.ink)
                .when(has_menu, |this| this.pr(px(24.0)))
                .child(card.name.clone()),
        );
    if !card.detail.is_empty() {
        content = content.child(
            div()
                .mt(px(1.0))
                .min_w_0()
                .truncate()
                .text_body()
                .text_color(colors.soft)
                .child(card.detail.clone()),
        );
    }
    if !card.amount.is_empty() {
        content = content.child(
            div()
                .mt(px(3.0))
                .min_w_0()
                .truncate()
                .whitespace_nowrap()
                .text_body()
                .text_color(colors.ink)
                .child(card.amount.clone()),
        );
    }
    content
}

impl BoardView {
    /// Makes a view showing the board block `block`. A block of another kind shows an
    /// empty board.
    pub fn new(block: Block, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            title: String::new(),
            columns: Vec::new(),
            counts: Vec::new(),
            loading_more: Vec::new(),
            move_to: None,
            column_width: None,
            cursor: None,
            board_scroll: ScrollHandle::new(),
            column_scrolls: Vec::new(),
            menus: Vec::new(),
            _menu_subscriptions: Vec::new(),
            _menu_observers: Vec::new(),
            observe_menus: true,
            keyboard_here: false,
            _focus_subscriptions: Vec::new(),
            drag: None,
            edge_scroll: None,
            column_bounds: Rc::new(RefCell::new(Vec::new())),
            card_heights: Rc::new(RefCell::new(Vec::new())),
            heights_pending: Rc::new(Cell::new(false)),
            measured_width: Rc::new(Cell::new(0.0)),
            reveal: None,
            open_menu: None,
            cards_motion: BoardMotion::default(),
            landing: None,
        };
        view.show(block, cx);
        view
    }

    /// Sets the width each column takes, when the page's layout gives one.
    pub fn set_column_width(&mut self, width: Option<f32>) {
        if self.column_width != width {
            self.column_width = width;
            self.card_heights.borrow_mut().clear();
        }
    }

    /// Shows the board block `block` in place of the one shown before, as a page gives
    /// it its cards.
    pub fn show(&mut self, block: Block, cx: &mut Context<Self>) {
        self.show_counted(block, Vec::new(), cx);
    }

    /// Shows the board block `block` with each column's true count, when it was read on
    /// its own.
    pub fn show_counted(&mut self, block: Block, counts: Vec<u64>, cx: &mut Context<Self>) {
        let (title, columns, move_to) = match block {
            Block::Board {
                title,
                columns,
                move_to,
            } => (title, columns, move_to),
            _ => (String::new(), Vec::new(), None),
        };
        self.counts = counts;
        self.loading_more.clear();
        self.card_heights.borrow_mut().clear();
        self.open_menu = None;
        let cursor = carry_cursor(&self.columns, self.cursor, &columns);
        let column_scrolls = keep_column_scrolls(&self.columns, &self.column_scrolls, &columns);
        if self.landing.as_ref().is_some_and(|landing| {
            !columns.get(landing.from.column).is_some_and(|column| {
                column
                    .cards
                    .iter()
                    .any(|card| card_key(card) == landing.key)
            })
        }) {
            self.landing = None;
        }
        self.cards_motion.show(&self.columns, &columns);
        let old_columns = std::mem::replace(&mut self.columns, columns);
        let old_menus = std::mem::take(&mut self.menus);
        let old_move_to = std::mem::replace(&mut self.move_to, move_to);
        let old_subscriptions = std::mem::take(&mut self._menu_subscriptions);
        self.title = title;
        self.cursor = cursor;
        self.column_scrolls = column_scrolls;
        self.build_menus(
            &old_columns,
            &old_menus,
            old_move_to.as_ref(),
            old_subscriptions,
            cx,
        );
        if let Some(spot) = self.cursor {
            self.scroll_cursor(spot);
        }
        cx.notify();
    }

    /// Adds cards under the cards already shown in one column, keeping what is on screen
    /// where it is.
    pub fn append_column(
        &mut self,
        column_index: usize,
        cards: Vec<BoardCard>,
        count: u64,
        cx: &mut Context<Self>,
    ) {
        let Some(column) = self.columns.get(column_index) else {
            return;
        };
        let value = column.value.clone();
        let old_columns = self.columns.clone();
        let old_keys: HashMap<u64, usize> = old_columns
            .iter()
            .enumerate()
            .flat_map(|(column_index, column)| {
                column
                    .cards
                    .iter()
                    .map(move |card| (card_key(card), column_index))
            })
            .collect();
        let old_menus = std::mem::take(&mut self.menus);
        let old_subscriptions = std::mem::take(&mut self._menu_subscriptions);
        let old_move_to = self.move_to.clone();
        let added = cards.len();
        self.columns[column_index].cards.extend(cards);
        self.cards_motion
            .appended(&old_keys, &self.columns, column_index);
        if let Some(heights) = self.card_heights.borrow_mut().get_mut(column_index) {
            heights.resize(heights.len() + added, None);
        }
        self.loading_more.retain(|loading| loading != &value);
        if let Some(slot) = self.counts.get_mut(column_index) {
            *slot = count;
        }
        self.build_menus(
            &old_columns,
            &old_menus,
            old_move_to.as_ref(),
            old_subscriptions,
            cx,
        );
        cx.notify();
    }

    /// Scrolls a column down to the card at `card_index`, for a picture.
    pub fn scroll_column_for_scene(
        &mut self,
        column_index: usize,
        card_index: usize,
        cx: &mut Context<Self>,
    ) {
        self.reveal = Some(Spot {
            column: column_index,
            card: card_index,
        });
        if let Some(handle) = self.column_scrolls.get_mut(column_index) {
            handle.scroll_to_top_of_item(card_index);
        }
        cx.notify();
    }

    /// Stops dimming a column's Show more button after its read failed.
    pub fn cancel_more(&mut self, value: &str, cx: &mut Context<Self>) {
        let before = self.loading_more.len();
        self.loading_more.retain(|loading| loading != value);
        if self.loading_more.len() != before {
            cx.notify();
        }
    }

    /// The other columns a card in the column at `column_index` can be moved to, with their
    /// names and values, in the board's order. A column with an empty value cannot be moved
    /// to and is left out.
    fn move_targets(columns: &[BoardColumn], column_index: usize) -> Vec<(String, String)> {
        columns
            .iter()
            .enumerate()
            .filter(|(index, other)| *index != column_index && !other.value.is_empty())
            .map(|(_, other)| (other.name.clone(), other.value.clone()))
            .collect()
    }

    /// Makes the move menu of every card that can be moved, with the other columns in the
    /// board's order. A card that is still there with the same columns to move to keeps its
    /// menu, so an open menu stays open.
    fn build_menus(
        &mut self,
        old_columns: &[BoardColumn],
        old_menus: &[Vec<Option<Entity<RowMenu>>>],
        old_move_to: Option<&BoardMove>,
        mut old_subscriptions: Vec<(EntityId, Subscription)>,
        cx: &mut Context<Self>,
    ) {
        self._menu_observers.clear();
        self.observe_menus = true;
        self.menus = Vec::new();
        self._menu_subscriptions = Vec::new();
        let Some(move_to) = self.move_to.clone() else {
            return;
        };
        let mut old_entries: Vec<OldMenu> = Vec::new();
        if old_move_to == Some(&move_to) {
            for (column_index, old_column_menus) in old_menus.iter().enumerate() {
                let targets = Self::move_targets(old_columns, column_index);
                for (card_index, menu) in old_column_menus.iter().enumerate() {
                    let Some(menu) = menu else {
                        continue;
                    };
                    let Some(card) = old_columns
                        .get(column_index)
                        .and_then(|column| column.cards.get(card_index))
                    else {
                        continue;
                    };
                    let Some(subscription_index) = old_subscriptions
                        .iter()
                        .position(|(id, _)| *id == menu.entity_id())
                    else {
                        continue;
                    };
                    let (_, subscription) = old_subscriptions.swap_remove(subscription_index);
                    old_entries.push(OldMenu {
                        card: card.clone(),
                        targets: targets.clone(),
                        menu: menu.clone(),
                        subscription,
                    });
                }
            }
        }
        let mut menus = Vec::with_capacity(self.columns.len());
        let mut subscriptions = Vec::new();
        for (column_index, column) in self.columns.iter().enumerate() {
            let targets = Self::move_targets(&self.columns, column_index);
            let mut column_menus = Vec::with_capacity(column.cards.len());
            for card in &column.cards {
                if card.row.is_none() || targets.is_empty() {
                    column_menus.push(None);
                    continue;
                }
                if let Some(index) = old_entries
                    .iter()
                    .position(|old| old.card.row == card.row && old.targets == targets)
                {
                    let old = old_entries.swap_remove(index);
                    subscriptions.push((old.menu.entity_id(), old.subscription));
                    column_menus.push(Some(old.menu));
                    continue;
                }
                let items = targets
                    .iter()
                    .map(|(name, _)| RowMenuItem::new(format!("Move to {name}")))
                    .collect::<Vec<_>>();
                let menu = cx.new(|cx| RowMenu::new(items, cx).no_tab_stop());
                let menu_id = menu.entity_id();
                let subscription =
                    cx.subscribe(&menu, move |this, _menu, event: &RowMenuEvent, cx| {
                        let RowMenuEvent::Taken(index) = event;
                        this.menu_taken(menu_id, *index, cx);
                    });
                subscriptions.push((menu_id, subscription));
                column_menus.push(Some(menu));
            }
            menus.push(column_menus);
        }
        self.menus = menus;
        self._menu_subscriptions = subscriptions;
    }

    /// The spot of the card whose menu is the one with `menu_id`.
    fn menu_spot(&self, menu_id: EntityId) -> Option<Spot> {
        for (column_index, column_menus) in self.menus.iter().enumerate() {
            for (card_index, menu) in column_menus.iter().enumerate() {
                if menu
                    .as_ref()
                    .is_some_and(|menu| menu.entity_id() == menu_id)
                {
                    return Some(Spot {
                        column: column_index,
                        card: card_index,
                    });
                }
            }
        }
        None
    }

    /// Tells the owner about the item at `index` taken from the menu with `menu_id`.
    fn menu_taken(&mut self, menu_id: EntityId, index: usize, cx: &mut Context<Self>) {
        let Some(spot) = self.menu_spot(menu_id) else {
            return;
        };
        let targets = Self::move_targets(&self.columns, spot.column);
        let Some((_, value)) = targets.get(index) else {
            return;
        };
        if value.is_empty() {
            return;
        }
        let Some(card) = self.card_at(spot).cloned() else {
            return;
        };
        let Some(move_to) = self.move_to.clone() else {
            return;
        };
        cx.emit(BoardEvent::Moved {
            card: Box::new(card),
            table: move_to.table,
            column: move_to.column,
            value: value.clone(),
        });
    }

    /// Watches the open state of each menu of the current board so that closing one
    /// puts the keyboard back on the board.
    fn watch_menus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.observe_menus {
            return;
        }
        self.observe_menus = false;
        self._menu_observers.clear();
        let mut entries = Vec::new();
        for (column_index, column_menus) in self.menus.iter().enumerate() {
            for (card_index, menu) in column_menus.iter().enumerate() {
                if let Some(menu) = menu {
                    entries.push((
                        Spot {
                            column: column_index,
                            card: card_index,
                        },
                        menu.clone(),
                    ));
                }
            }
        }
        for (spot, menu) in entries {
            let mut was_open = menu.read(cx).is_open();
            if was_open {
                self.open_menu = Some(spot);
            }
            let observer = cx.observe_in(&menu, window, move |this, menu, window, cx| {
                let open = menu.read(cx).is_open();
                if open == was_open {
                    return;
                }
                was_open = open;
                if open {
                    this.open_menu = Some(spot);
                    this.cursor = Some(spot);
                    this.keyboard_here = true;
                    cx.notify();
                } else {
                    this.menu_closed(&menu, window, cx);
                }
            });
            self._menu_observers.push(observer);
        }
    }

    /// Puts the keyboard back on the board after a menu closes, unless the person moved
    /// it somewhere else.
    fn menu_closed(&mut self, menu: &Entity<RowMenu>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(spot) = self.menu_spot(menu.entity_id())
            && self.open_menu == Some(spot)
        {
            self.open_menu = None;
        }
        let menu_focused = menu.read(cx).focus_handle(cx).is_focused(window);
        let board_focused = self.focus_handle.is_focused(window);
        let none_focused = window.focused(cx).is_none();
        if menu_focused || board_focused || none_focused {
            self.keyboard_here = true;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        } else {
            let another_menu_focused = self
                .menus
                .iter()
                .flatten()
                .flatten()
                .any(|other| other.read(cx).focus_handle(cx).is_focused(window));
            self.keyboard_here = another_menu_focused;
        }
    }

    /// Whether a move menu is open on any card.
    fn any_menu_open(&self, cx: &App) -> bool {
        self.menus
            .iter()
            .flatten()
            .flatten()
            .any(|menu| menu.read(cx).is_open())
    }

    /// The column under `pointer` that a card from the column at `from` can move to.
    fn drag_target(&self, pointer: Point<Pixels>, from: usize) -> Option<usize> {
        let bounds = self.column_bounds.borrow();
        bounds
            .iter()
            .enumerate()
            .take(self.columns.len())
            .find_map(|(index, bounds)| {
                let bounds = bounds.as_ref()?;
                (bounds.contains(&pointer)
                    && index != from
                    && !self.columns[index].value.is_empty())
                .then_some(index)
            })
    }

    /// Tells the owner about a card dropped on the column at `target`, when it can go there.
    fn drop_card(&mut self, drag: &CardDrag, target: usize, value: &str, cx: &mut Context<Self>) {
        if target == drag.from.column || value.is_empty() {
            return;
        }
        cx.emit(BoardEvent::Moved {
            card: Box::new(drag.card.clone()),
            table: drag.move_to.table.clone(),
            column: drag.move_to.column.clone(),
            value: value.to_string(),
        });
        let wait = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LANDING_WAIT).await;
            this.update(cx, |this, cx| this.end_landing(cx)).ok();
        });
        self.landing = Some(Landing {
            card: drag.card.clone(),
            key: card_key(&drag.card),
            from: drag.from,
            target,
            _wait: wait,
        });
        cx.notify();
    }

    /// Sends a dropped card back to its old column when its change did not come back.
    fn end_landing(&mut self, cx: &mut Context<Self>) {
        let Some(landing) = self.landing.take() else {
            return;
        };
        let seen = self.cards_motion.places.borrow().get(&landing.key).copied();
        if let Some(from) = seen {
            *self.cards_motion.flying.borrow_mut() = Some(Flight {
                key: landing.key,
                from,
            });
        }
        cx.notify();
    }

    /// Which way the board follows a dragged card at `pointer`: -1 left, 1 right, 0 still.
    fn edge_scroll_dir(&self, pointer: Point<Pixels>) -> i8 {
        let bounds = self.board_scroll.bounds();
        if bounds.size.width <= px(0.0) || pointer.y < bounds.top() || pointer.y > bounds.bottom() {
            return 0;
        }
        let offset = self.board_scroll.offset().x;
        let max = self.board_scroll.max_offset().x;
        let left = (pointer.x - bounds.left()).abs();
        let right = (bounds.right() - pointer.x).abs();
        let to_left = left <= px(EDGE_ZONE) && offset < px(-0.5);
        let to_right = right <= px(EDGE_ZONE) && offset > -max + px(0.5);
        if to_left && (!to_right || left <= right) {
            -1
        } else if to_right {
            1
        } else {
            0
        }
    }

    /// Notes where the pointer is while a card is dragged.
    fn drag_moved(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(from) = self.drag.as_ref().map(|drag| drag.spot.column) else {
            return;
        };
        let target = self.drag_target(pointer, from);
        let scroll = self.edge_scroll_dir(pointer);
        if let Some(drag) = self.drag.as_mut()
            && (drag.pointer != pointer || drag.target != target || drag.scroll != scroll)
        {
            drag.pointer = pointer;
            drag.target = target;
            drag.scroll = scroll;
            cx.notify();
        }
    }

    /// Keeps the board following a dragged card at its side until the drag ends.
    fn start_edge_scroll(&mut self, cx: &mut Context<Self>) {
        if self.edge_scroll.is_some() {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let alive = this
                    .update(cx, |this, cx| this.edge_scroll_step(cx))
                    .unwrap_or(false);
                if !alive {
                    break;
                }
            }
        });
        self.edge_scroll = Some(task);
    }

    /// One tick of the board following a dragged card at its side.
    fn edge_scroll_step(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((from, pointer)) = self
            .drag
            .as_ref()
            .map(|drag| (drag.spot.column, drag.pointer))
        else {
            return false;
        };
        let target = self.drag_target(pointer, from);
        let dir = self.edge_scroll_dir(pointer);
        let mut changed = false;
        if let Some(drag) = self.drag.as_mut() {
            if drag.target != target {
                drag.target = target;
                changed = true;
            }
            if drag.scroll != dir {
                drag.scroll = dir;
                changed = true;
            }
        }
        if dir != 0 {
            let offset = self.board_scroll.offset();
            let max = self.board_scroll.max_offset();
            let next_x = (offset.x - px(EDGE_STEP * f32::from(dir)))
                .max(-max.x)
                .min(px(0.0));
            if next_x != offset.x {
                self.board_scroll.set_offset(point(next_x, offset.y));
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
        true
    }

    /// Notes that the card at `spot` has started to be dragged.
    fn begin_drag(
        &mut self,
        spot: Spot,
        pointer: Point<Pixels>,
        grip: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.drag.is_some() {
            return;
        }
        self.landing = None;
        let target = self.drag_target(pointer, spot.column);
        let scroll = self.edge_scroll_dir(pointer);
        self.drag = Some(DragState {
            spot,
            pointer,
            grip,
            target,
            scroll,
        });
        self.start_edge_scroll(cx);
        cx.notify();
    }

    /// Where to press on the first card of `from` and let go on the column at `to`, for the
    /// walk-through's drag.
    pub fn drag_points_for_scene(
        &self,
        from: usize,
        to: usize,
    ) -> Option<(Point<Pixels>, Point<Pixels>)> {
        let bounds = self.column_bounds.borrow();
        let source = bounds.get(from)?.as_ref()?;
        let target = bounds.get(to)?.as_ref()?;
        let press = point(source.left() + px(40.0), source.top() + px(55.0));
        let release = point(
            target.left() + target.size.width * 0.5,
            target.top() + px(100.0),
        );
        Some((press, release))
    }

    /// Ends a drag in progress, sending the card home from where it hung.
    fn finish_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            if let Some(card) = self.card_at(drag.spot) {
                let key = card_key(card);
                let from = drag.pointer - drag.grip;
                *self.cards_motion.flying.borrow_mut() = Some(Flight { key, from });
                self.cards_motion.entering.remove(&key);
            }
            self.edge_scroll = None;
            cx.notify();
        }
    }

    /// Escape stops a drag in progress without moving the card.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_none() || event.keystroke.key != "escape" {
            return;
        }
        cx.stop_active_drag(window);
        self.finish_drag(cx);
        cx.stop_propagation();
        window.prevent_default();
    }

    /// Watches mouse releases in the window so a drag ends even outside the board.
    fn drag_tracker(&self, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity().downgrade();
        canvas(
            |_, _, _| {},
            move |_, _, window, _cx| {
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, cx| {
                    if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                        return;
                    }
                    entity.update(cx, |this, cx| this.finish_drag(cx)).ok();
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    /// The card at `spot`, when there is one.
    fn card_at(&self, spot: Spot) -> Option<&BoardCard> {
        self.columns.get(spot.column)?.cards.get(spot.card)
    }

    /// Scrolls the board sideways and the card's column down so that the card is in view.
    fn scroll_cursor(&mut self, spot: Spot) {
        self.reveal = Some(spot);
        self.board_scroll.scroll_to_item(spot.column);
        if let Some(handle) = self.column_scrolls.get(spot.column) {
            handle.scroll_to_item(spot.card);
        }
    }

    /// Puts the keys on `next`, scrolls it into view and draws the board again.
    fn set_cursor(&mut self, next: Option<Spot>, cx: &mut Context<Self>) {
        if next == self.cursor {
            if let Some(spot) = next {
                self.scroll_cursor(spot);
                cx.notify();
            }
            return;
        }
        self.cursor = next;
        if let Some(spot) = next {
            self.scroll_cursor(spot);
        }
        cx.notify();
    }

    /// Takes a click on a card: the board takes the keyboard and the keys go on that card.
    fn click_card(&mut self, spot: Spot, opens: Option<SheetRef>, cx: &mut Context<Self>) {
        if self.card_at(spot).is_none() {
            return;
        }
        self.cursor = Some(spot);
        self.keyboard_here = true;
        cx.notify();
        if let Some(opens) = opens {
            cx.emit(BoardEvent::Opened(opens));
        }
    }

    /// Opens the sheet of the card the keys are on, when it opens one.
    fn open_cursor(&mut self, cx: &mut Context<Self>) {
        let Some(spot) = self.cursor else {
            return;
        };
        let Some(card) = self.card_at(spot) else {
            return;
        };
        if let (Some(sheet), Some(key)) = (&card.sheet, &card.key) {
            cx.emit(BoardEvent::Opened(SheetRef {
                kind: sheet.clone(),
                key: key.clone(),
            }));
        }
    }

    /// Moves the keys down a card.
    fn on_move_down(&mut self, _: &MoveDown, _window: &mut Window, cx: &mut Context<Self>) {
        if self.any_menu_open(cx) {
            return;
        }
        let next = step_down(&self.columns, self.cursor);
        self.set_cursor(next, cx);
    }

    /// Moves the keys up a card.
    fn on_move_up(&mut self, _: &MoveUp, _window: &mut Window, cx: &mut Context<Self>) {
        if self.any_menu_open(cx) {
            return;
        }
        let next = step_up(&self.columns, self.cursor);
        self.set_cursor(next, cx);
    }

    /// Moves the keys to the column on the left that has cards.
    fn on_move_left(&mut self, _: &MoveLeft, _window: &mut Window, cx: &mut Context<Self>) {
        if self.any_menu_open(cx) {
            return;
        }
        let next = step_sideways(&self.columns, self.cursor, false);
        self.set_cursor(next, cx);
    }

    /// Moves the keys to the column on the right that has cards.
    fn on_move_right(&mut self, _: &MoveRight, _window: &mut Window, cx: &mut Context<Self>) {
        if self.any_menu_open(cx) {
            return;
        }
        let next = step_sideways(&self.columns, self.cursor, true);
        self.set_cursor(next, cx);
    }

    /// Moves the keys to the column's first card.
    fn on_move_to_first(&mut self, _: &MoveToFirst, _window: &mut Window, cx: &mut Context<Self>) {
        if self.any_menu_open(cx) {
            return;
        }
        let next = step_first(&self.columns, self.cursor);
        self.set_cursor(next, cx);
    }

    /// Moves the keys to the column's last card.
    fn on_move_to_last(&mut self, _: &MoveToLast, _window: &mut Window, cx: &mut Context<Self>) {
        if self.any_menu_open(cx) {
            return;
        }
        let next = step_last(&self.columns, self.cursor);
        self.set_cursor(next, cx);
    }

    /// Opens the sheet of the card the keys are on.
    fn on_open(&mut self, _: &Open, _window: &mut Window, cx: &mut Context<Self>) {
        if self.any_menu_open(cx) {
            return;
        }
        self.open_cursor(cx);
    }

    /// Opens the move menu of the card the keys are on.
    fn on_menu(&mut self, _: &Menu, window: &mut Window, cx: &mut Context<Self>) {
        if self.any_menu_open(cx) {
            return;
        }
        let Some(spot) = self.cursor else {
            return;
        };
        let Some(menu) = self
            .menus
            .get(spot.column)
            .and_then(|column| column.get(spot.card))
            .and_then(|menu| menu.clone())
        else {
            return;
        };
        let handle = menu.focus_handle(cx);
        handle.dispatch_action(&blank_ui::row_menu::Activate, window, cx);
        window.focus(&handle, cx);
        self.keyboard_here = true;
    }

    /// What stands above the columns.
    fn render_title(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        div()
            .flex_none()
            .mb(px(12.0))
            .min_w_0()
            .truncate()
            .text_strong()
            .text_color(colors.ink)
            .child(self.title.clone())
            .into_any_element()
    }

    /// The quiet button under a column's last card that reads more of its cards, when the
    /// column holds more than it shows.
    fn render_show_more(
        &self,
        column_index: usize,
        column: &BoardColumn,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let count = self.counts.get(column_index).copied()?;
        let shown = column.cards.len() as u64;
        if count <= shown {
            return None;
        }
        let step = (count - shown).min(u64::from(BOARD_CARDS));
        let loading = self.loading_more.iter().any(|value| value == &column.value);
        let colors = cx.theme().colors;
        let pending = column.value.clone();
        let value = column.value.clone();
        let mut button = div()
            .id(("board-show-more", column_index))
            .w_full()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(sizes::CONTROL_HEIGHT))
            .px(px(12.0))
            .rounded(px(sizes::CORNER_CONTROL))
            .text_button()
            .text_color(if loading { colors.off } else { colors.ink })
            .child(format!("Show {step} more"));
        if !loading {
            button = button
                .cursor_pointer()
                .hover(move |style| style.bg(colors.fill))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    if this.loading_more.iter().any(|loading| loading == &pending) {
                        return;
                    }
                    this.loading_more.push(pending.clone());
                    cx.emit(BoardEvent::ShowMore {
                        value: value.clone(),
                    });
                    cx.notify();
                }));
        }
        Some(button.into_any_element())
    }

    /// One column: its heading above its body of cards.
    fn render_column(
        &self,
        column_index: usize,
        column: &BoardColumn,
        snap: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let count = self
            .counts
            .get(column_index)
            .copied()
            .unwrap_or(column.cards.len() as u64);
        let heading = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(7.0))
            .px(px(4.0))
            .pb(px(9.0))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_strong()
                    .text_color(colors.ink)
                    .child(column.name.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(grouped(count)),
            );

        let space = motion::GlideSpace::new();
        let mut body = div()
            .id(("board-column-body", column_index))
            .flex()
            .flex_col()
            .gap(px(CARD_GAP))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.column_scrolls[column_index]);

        if column.cards.is_empty() {
            body = body.child(
                div()
                    .w_full()
                    .py(px(12.0))
                    .text_center()
                    .text_meta()
                    .text_color(colors.soft)
                    .child("Nothing here."),
            );
        } else {
            let heights: Vec<Option<Pixels>> = self
                .card_heights
                .borrow()
                .get(column_index)
                .cloned()
                .unwrap_or_default();
            let all_known = (0..column.cards.len())
                .all(|index| heights.get(index).copied().flatten().is_some());
            let scroll = &self.column_scrolls[column_index];
            let viewport = scroll.bounds();
            let viewport_height = f32::from(viewport.size.height);
            let scroll_top = -f32::from(scroll.offset().y);
            let view_top = scroll_top - CARD_MARGIN;
            let view_bottom = scroll_top + viewport_height + CARD_MARGIN;
            let mut y = 0.0f32;
            for (card_index, card) in column.cards.iter().enumerate() {
                let height = heights.get(card_index).copied().flatten();
                let spot = Spot {
                    column: column_index,
                    card: card_index,
                };
                if self.drag.as_ref().is_some_and(|drag| drag.spot == spot) {
                    continue;
                }
                let key = card_key(card);
                if self
                    .landing
                    .as_ref()
                    .is_some_and(|landing| landing.key == key)
                {
                    continue;
                }
                let kept = self.cursor == Some(spot)
                    || self.open_menu == Some(spot)
                    || self.reveal == Some(spot)
                    || self.cards_motion.is_flying(key);
                let draw = !all_known
                    || viewport_height <= 0.0
                    || kept
                    || height.is_none_or(|height| {
                        let top = y;
                        let bottom = y + f32::from(height);
                        bottom >= view_top && top <= view_bottom
                    });
                if draw {
                    let flight = self.cards_motion.take_flight(key);
                    let mut element = self.render_card(column_index, card_index, card, cx);
                    if flight.is_none()
                        && let Some(generation) = self.cards_motion.entering.get(&key)
                    {
                        element = motion::Appear::new(
                            (
                                gpui::ElementId::from(("board-card-appear", key)),
                                generation.to_string(),
                            ),
                            div().flex_none().w_full().child(element),
                        )
                        .duration(motion::QUICK)
                        .into_any_element();
                    }
                    let mut glided = space
                        .glide(("board-card-glide", key), element)
                        .ground(colors.bg)
                        .ground_radius(px(6.0))
                        .skip(snap);
                    if let Some(from) = flight {
                        glided = glided.from(from);
                    }
                    body = body.child(glided);
                } else if let Some(height) = height {
                    body = body.child(div().flex_none().w_full().h(height));
                }
                if let Some(height) = height {
                    y += f32::from(height) + CARD_GAP;
                }
            }
        }
        if let Some(landing) = self.landing.as_ref()
            && landing.target == column_index
        {
            let card = self.render_card(landing.from.column, landing.from.card, &landing.card, cx);
            let mut glided = space
                .glide(("board-card-glide", landing.key), card)
                .ground(colors.bg)
                .ground_radius(px(6.0));
            if let Some(from) = self.cards_motion.take_flight(landing.key) {
                glided = glided.from(from);
            }
            body = body.child(glided);
        }
        if let Some(drag) = self.drag.as_ref()
            && drag.target == Some(column_index)
        {
            let height = self
                .card_heights
                .borrow()
                .get(drag.spot.column)
                .and_then(|heights| heights.get(drag.spot.card))
                .copied()
                .flatten()
                .unwrap_or(px(72.0));
            body = body.child(div().flex_none().w_full().h(height));
        }
        if let Some(more) = self.render_show_more(column_index, column, cx) {
            body = body.child(more);
        }
        let scroll = self.column_scrolls[column_index].offset();
        let body = space.frame(scroll, body);

        let lit = self.drag.as_ref().and_then(|drag| drag.target) == Some(column_index);
        let bounds_cell = self.column_bounds.clone();
        let measure = canvas(
            move |bounds, _, _| {
                let mut all = bounds_cell.borrow_mut();
                if all.len() <= column_index {
                    all.resize(column_index + 1, None);
                }
                all[column_index] = Some(bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let drop_value = column.value.clone();

        let column_box = div()
            .relative()
            .flex()
            .flex_col()
            .h_full()
            .px(px(10.0))
            .pt(px(12.0))
            .pb(px(16.0))
            .when(column_index > 0, |this| {
                this.border_l_1().border_color(colors.line)
            })
            .on_drop(cx.listener(move |this, drag: &CardDrag, _window, cx| {
                this.drop_card(drag, column_index, &drop_value, cx);
            }));
        let column_box = match self.column_width {
            Some(width) => column_box.flex_none().w(px(width)).min_w_0(),
            None => column_box
                .flex_grow(1.0)
                .flex_shrink(0.0)
                .flex_basis(relative(0.0))
                .min_w(px(MIN_COLUMN_WIDTH))
                .max_w(px(MAX_COLUMN_WIDTH)),
        };
        let column_box = column_box.child(heading).child(body).child(measure);
        let column_box = if lit {
            column_box.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .border_2()
                    .border_color(colors.focus),
            )
        } else {
            column_box
        };
        column_box.into_any_element()
    }

    /// One card: its name, then its detail and amount when they are there.
    fn render_card(
        &self,
        column_index: usize,
        card_index: usize,
        card: &BoardCard,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let spot = Spot {
            column: column_index,
            card: card_index,
        };
        let is_cursor = self.cursor == Some(spot);
        let opens = match (&card.sheet, &card.key) {
            (Some(sheet), Some(key)) => Some(SheetRef {
                kind: sheet.clone(),
                key: key.clone(),
            }),
            _ => None,
        };
        let menu = self
            .menus
            .get(column_index)
            .and_then(|column| column.get(card_index))
            .and_then(|menu| menu.clone());
        let has_menu = menu.is_some();
        let dragging = self.drag.as_ref().is_some_and(|drag| drag.spot == spot);
        let background = if is_cursor { colors.pick } else { colors.tile };
        let card_width = Rc::new(Cell::new(px(0.0)));
        let measured_width = card_width.clone();
        let card_key_number = card_key(card);
        let places = self.cards_motion.places.clone();
        let click_opens = opens.clone();
        let mut element = div()
            .id((
                gpui::ElementId::from(("board-card", column_index)),
                card_index.to_string(),
            ))
            .relative()
            .flex_none()
            .w_full()
            .rounded(px(6.0))
            .border_1()
            .border_color(colors.edge)
            .bg(background)
            .hover(move |style| style.border_color(colors.edge_over))
            .when(dragging, |this| this.opacity(0.4))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus_handle, cx);
                this.click_card(spot, click_opens.clone(), cx);
            }))
            .child(card_content(card, has_menu, colors).id((
                gpui::ElementId::from(("board-card-hit", column_index)),
                card_index.to_string(),
            )))
            .child({
                let heights = self.card_heights.clone();
                let pending = self.heights_pending.clone();
                let view = cx.entity().downgrade();
                canvas(
                    move |bounds, window, app_cx| {
                        measured_width.set(px(f32::from(bounds.size.width) + 2.0));
                        places
                            .borrow_mut()
                            .insert(card_key_number, bounds.origin - point(px(1.0), px(1.0)));
                        let height = px(f32::from(bounds.size.height) + 2.0);
                        let changed = {
                            let mut all = heights.borrow_mut();
                            if all.len() <= column_index {
                                all.resize_with(column_index + 1, Vec::new);
                            }
                            let column = &mut all[column_index];
                            if column.len() <= card_index {
                                column.resize(card_index + 1, None);
                            }
                            if column[card_index] != Some(height) {
                                column[card_index] = Some(height);
                                true
                            } else {
                                false
                            }
                        };
                        if changed && !pending.replace(true) {
                            let pending = pending.clone();
                            let view = view.clone();
                            window.defer(app_cx, move |_window, app_cx| {
                                pending.set(false);
                                if let Some(view) = view.upgrade() {
                                    view.update(app_cx, |_, cx| cx.notify());
                                }
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full()
            })
            .when_some(menu, |this, menu| {
                this.child(div().absolute().top(px(6.0)).right(px(6.0)).child(menu))
            });
        let move_to = if has_menu { self.move_to.clone() } else { None };
        if let Some(move_to) = move_to {
            let preview_width = card_width.clone();
            let board = cx.entity().downgrade();
            element = element.cursor(CursorStyle::OpenHand).on_drag(
                CardDrag {
                    from: spot,
                    card: card.clone(),
                    move_to,
                },
                move |drag: &CardDrag, offset, window, cx| {
                    let width = preview_width.get();
                    let preview = drag.card.clone();
                    if let Some(board) = board.upgrade() {
                        let pointer = window.mouse_position();
                        let handle = board.update(cx, |this, cx| {
                            this.begin_drag(drag.from, pointer, offset, cx);
                            this.focus_handle.clone()
                        });
                        window.focus(&handle, cx);
                        window.defer(cx, |window, cx| {
                            cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
                        });
                    }
                    cx.new(|_| CardGhost {
                        card: preview,
                        width,
                        background,
                    })
                },
            );
        } else if opens.is_some() {
            element = element.cursor_pointer();
        }
        element.into_any_element()
    }
}

impl EventEmitter<BoardEvent> for BoardView {}

/// Registers the board's key bindings (key context "Board"). Call once at start-up.
pub fn bind_board_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", MoveDown, Some("Board")),
        KeyBinding::new("up", MoveUp, Some("Board")),
        KeyBinding::new("left", MoveLeft, Some("Board")),
        KeyBinding::new("right", MoveRight, Some("Board")),
        KeyBinding::new("home", MoveToFirst, Some("Board")),
        KeyBinding::new("end", MoveToLast, Some("Board")),
        KeyBinding::new("enter", Open, Some("Board")),
        KeyBinding::new("space", Menu, Some("Board")),
    ]);
}

impl Focusable for BoardView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for BoardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self._focus_subscriptions.is_empty() {
            let focus_handle = self.focus_handle.clone();
            let on_focus = cx.on_focus(&focus_handle, window, |this, _window, _cx| {
                this.keyboard_here = true;
            });
            let on_blur = cx.on_blur(&focus_handle, window, |this, window, cx| {
                let on_menu = this
                    .menus
                    .iter()
                    .flatten()
                    .flatten()
                    .any(|menu| menu.read(cx).focus_handle(cx).is_focused(window));
                this.keyboard_here = on_menu;
            });
            let on_focus_lost = cx.on_focus_lost(window, |this, window, cx| {
                if this.keyboard_here {
                    window.focus(&this.focus_handle, cx);
                }
            });
            self._focus_subscriptions = vec![on_focus, on_blur, on_focus_lost];
        }
        self.watch_menus(window, cx);
        let tracker = self.drag_tracker(cx);
        let drag_moves = cx.entity().downgrade();
        let mut root = div()
            .id(("board-view", cx.entity_id()))
            .track_focus(&self.focus_handle)
            .key_context("Board")
            .relative()
            .on_key_down(cx.listener(Self::on_key_down))
            .on_drag_move::<CardDrag>(move |event: &DragMoveEvent<CardDrag>, _window, cx| {
                let pointer = event.event.position;
                drag_moves
                    .update(cx, |this, cx| this.drag_moved(pointer, cx))
                    .ok();
            })
            .on_action(cx.listener(Self::on_move_down))
            .on_action(cx.listener(Self::on_move_up))
            .on_action(cx.listener(Self::on_move_left))
            .on_action(cx.listener(Self::on_move_right))
            .on_action(cx.listener(Self::on_move_to_first))
            .on_action(cx.listener(Self::on_move_to_last))
            .on_action(cx.listener(Self::on_open))
            .on_action(cx.listener(Self::on_menu))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .size_full()
            .child(self.render_title(cx));

        if self.columns.is_empty() {
            return root.child(div().flex_1().min_h_0().w_full().child(
                EmptyState::new("board-empty", "This board has no columns yet.").centered(),
            ));
        }

        let mut columns = div()
            .id(("board-columns", cx.entity_id()))
            .flex()
            .flex_row()
            .items_stretch()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .overflow_x_scroll()
            .track_scroll(&self.board_scroll);
        let snap = mem::take(&mut self.cards_motion.snap);
        for (column_index, column) in self.columns.iter().enumerate() {
            columns = columns.child(self.render_column(column_index, column, snap, cx));
        }
        let heights = self.card_heights.clone();
        let pending = self.heights_pending.clone();
        let measured_width = self.measured_width.clone();
        let measure_view = cx.entity().downgrade();
        let width_measure = canvas(
            move |bounds, window, app_cx| {
                let width = f32::from(bounds.size.width);
                let old = measured_width.get();
                if old > 0.0 && (old - width).abs() > 0.5 {
                    for column in heights.borrow_mut().iter_mut() {
                        column.fill(None);
                    }
                    if !pending.replace(true) {
                        let pending = pending.clone();
                        let view = measure_view.clone();
                        window.defer(app_cx, move |_window, app_cx| {
                            pending.set(false);
                            if let Some(view) = view.upgrade() {
                                view.update(app_cx, |_, cx| cx.notify());
                            }
                        });
                    }
                }
                measured_width.set(width);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        root = root
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(columns)
                    .child(Scrollbar::horizontal("board-scrollbar", &self.board_scroll)),
            )
            .child(tracker)
            .child(width_measure);
        if self.reveal.take().is_some() {
            let view = cx.entity();
            window.defer(cx, move |_window, cx| {
                view.update(cx, |_, cx| cx.notify());
            });
        }
        root
    }
}

#[cfg(test)]
mod tests {
    //! Tests for where the board's keys go.

    use super::*;

    /// The columns of a board block written as JSON.
    fn columns(json: &str) -> Vec<BoardColumn> {
        match Block::from_json(json) {
            Some(Block::Board { columns, .. }) => columns,
            _ => panic!("expected a board"),
        }
    }

    #[test]
    fn keys_move_between_cards_and_stay_on_a_card_when_the_board_changes() {
        let board = columns(
            r#"{"kind":"board","title":"Jobs","columns":[
                {"name":"Quoted","cards":[{"name":"a","row":{"id":1}},{"name":"b","row":{"id":2}}]},
                {"name":"Waiting","cards":[]},
                {"name":"Scheduled","cards":[{"name":"c","row":{"id":3}}]},
                {"name":"Done","cards":[{"name":"d","row":{"id":4}},{"name":"e","row":{"id":5}},{"name":"f","row":{"id":6}}]}
            ]}"#,
        );

        // The first press lands on the first card; Up stops at the top.
        assert_eq!(step_down(&board, None), Some(Spot { column: 0, card: 0 }));
        assert_eq!(
            step_up(&board, Some(Spot { column: 0, card: 0 })),
            Some(Spot { column: 0, card: 0 })
        );
        assert_eq!(
            step_last(&board, Some(Spot { column: 0, card: 0 })),
            Some(Spot { column: 0, card: 1 })
        );
        assert_eq!(
            step_first(&board, Some(Spot { column: 0, card: 1 })),
            Some(Spot { column: 0, card: 0 })
        );
        assert_eq!(
            step_down(&board, Some(Spot { column: 0, card: 1 })),
            Some(Spot { column: 0, card: 1 })
        );

        // Right skips the empty column and takes the last card when the column has fewer.
        assert_eq!(
            step_sideways(&board, Some(Spot { column: 0, card: 1 }), true),
            Some(Spot { column: 2, card: 0 })
        );
        assert_eq!(
            step_sideways(&board, Some(Spot { column: 2, card: 0 }), true),
            Some(Spot { column: 3, card: 0 })
        );
        assert_eq!(
            step_down(&board, Some(Spot { column: 3, card: 0 })),
            Some(Spot { column: 3, card: 1 })
        );
        assert_eq!(
            step_down(&board, Some(Spot { column: 3, card: 1 })),
            Some(Spot { column: 3, card: 2 })
        );
        assert_eq!(
            step_down(&board, Some(Spot { column: 3, card: 2 })),
            Some(Spot { column: 3, card: 2 })
        );
        // Ends stop still.
        assert_eq!(
            step_sideways(&board, Some(Spot { column: 3, card: 2 }), true),
            Some(Spot { column: 3, card: 2 })
        );
        assert_eq!(
            step_sideways(&board, Some(Spot { column: 0, card: 0 }), false),
            Some(Spot { column: 0, card: 0 })
        );
        // Left skips the empty column and clamps to the shorter column.
        assert_eq!(
            step_sideways(&board, Some(Spot { column: 3, card: 2 }), false),
            Some(Spot { column: 2, card: 0 })
        );
        assert_eq!(
            step_sideways(&board, Some(Spot { column: 2, card: 0 }), false),
            Some(Spot { column: 0, card: 0 })
        );

        let before = columns(
            r#"{"kind":"board","title":"Jobs","columns":[
                {"name":"Quoted","cards":[{"name":"a","row":{"id":1}},{"name":"b","row":{"id":2}}]},
                {"name":"Scheduled","cards":[{"name":"c","row":{"id":3}},{"name":"d","row":{"id":4}},{"name":"e","row":{"id":5}}]},
                {"name":"Done","cards":[{"name":"f","row":{"id":6}}]}
            ]}"#,
        );
        let on_e = Some(Spot { column: 1, card: 2 });

        // The card moved to another column: the keys go with it.
        let moved = columns(
            r#"{"kind":"board","title":"Jobs","columns":[
                {"name":"Quoted","cards":[{"name":"a","row":{"id":1}},{"name":"b","row":{"id":2}}]},
                {"name":"Scheduled","cards":[{"name":"d","row":{"id":4}},{"name":"c","row":{"id":3}}]},
                {"name":"Done","cards":[{"name":"f","row":{"id":6}},{"name":"e","row":{"id":5}}]}
            ]}"#,
        );
        assert_eq!(
            carry_cursor(&before, on_e, &moved),
            Some(Spot { column: 2, card: 1 })
        );

        // The card is gone: the keys go to the nearest card left.
        let gone = columns(
            r#"{"kind":"board","title":"Jobs","columns":[
                {"name":"Quoted","cards":[{"name":"a","row":{"id":1}},{"name":"b","row":{"id":2}}]},
                {"name":"Scheduled","cards":[{"name":"d","row":{"id":4}},{"name":"c","row":{"id":3}}]},
                {"name":"Done","cards":[{"name":"f","row":{"id":6}}]}
            ]}"#,
        );
        assert_eq!(
            carry_cursor(&before, on_e, &gone),
            Some(Spot { column: 1, card: 1 })
        );
        // With that column empty too, the nearest column is the one on the left.
        let emptied = columns(
            r#"{"kind":"board","title":"Jobs","columns":[
                {"name":"Quoted","cards":[{"name":"a","row":{"id":1}},{"name":"b","row":{"id":2}}]},
                {"name":"Scheduled","cards":[]},
                {"name":"Done","cards":[{"name":"f","row":{"id":6}}]}
            ]}"#,
        );
        assert_eq!(
            carry_cursor(&before, on_e, &emptied),
            Some(Spot { column: 0, card: 1 })
        );
        assert_eq!(carry_cursor(&before, None, &moved), None);
        assert_eq!(carry_cursor(&before, on_e, &[]), None);
    }
}
