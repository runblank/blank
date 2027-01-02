//! One page of blocks: its figures, charts, short lists and boards.

use std::collections::{HashMap, HashSet};

use blank_core::{ActionWhatsApp, Block, BoardCard, ChartPeriod, Open, Page, Tone};
use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::{
    Button, EmptyState, NumberTile, PickChoice, ProgressBar, Segmented, SegmentedEvent, TextStyles,
    TileTone, WorkingRing, WorkingRingSize, icons,
};
use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, IntoElement, Pixels, Render, ScrollHandle,
    StyleRefinement, Subscription, Window, div, point, prelude::*, px, relative,
};

use crate::{
    actions::OpenRow,
    board_view::{BoardEvent, BoardView},
    calendar_view::{CalendarEvent, CalendarView},
    page_chart::chart_block,
    page_timeline::{PageTimeline, show_timelines},
    room::Room,
};

/// How a board, calendar or timeline block takes the room its frame gives it.
fn block_style() -> StyleRefinement {
    StyleRefinement::default()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
}

/// The space between two rows and between two blocks of a row.
const GAP: f32 = 16.0;
/// The space above a block's content.
const BLOCK_PAD_TOP: f32 = 14.0;
/// The space at each side of a block's content.
const BLOCK_PAD_SIDE: f32 = 26.0;
/// The space under a block's content.
const BLOCK_PAD_BOTTOM: f32 = 18.0;
/// The height of a chart block, frame included.
const TALL_BLOCK_HEIGHT: f32 = 280.0;
/// The height of a board block, frame included.
const BOARD_BLOCK_HEIGHT: f32 = 420.0;
/// The height of a calendar block, frame included, enough for a month of six weeks.
const CALENDAR_BLOCK_HEIGHT: f32 = 700.0;
/// The narrowest most blocks of a page may be.
const MIN_BLOCK_WIDTH: f32 = 240.0;
/// How far the Up and Down keys scroll a page.
const SCROLL_STEP: f32 = 40.0;

/// The narrowest a growing block may be and still be read: the names in a calendar, and the
/// three texts of a row.
fn least_width(block: &Block) -> f32 {
    match block {
        Block::Calendar { .. } => 560.0,
        Block::Timeline { .. } => 480.0,
        Block::Board { .. } | Block::Rows { .. } => 380.0,
        _ => MIN_BLOCK_WIDTH,
    }
}

/// Splits a row's blocks into the lines they fit on in `available` pixels, keeping their
/// order. Each width is a block's fixed width, or the narrowest a growing block may be.
/// Every line holds at least one block.
fn lines_of_widths(widths: &[f32], available: f32) -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    let mut start = 0;
    while start < widths.len() {
        let mut end = start + 1;
        let mut used = widths[start];
        while end < widths.len() && used + GAP + widths[end] <= available {
            used += GAP + widths[end];
            end += 1;
        }
        lines.push((start, end));
        start = end;
    }
    lines
}

/// What the open page holds right now.
enum State {
    /// The page has not been read yet.
    Reading,
    /// The page was read and holds these blocks.
    Shown(Page),
    /// The page is no longer there or could not be read.
    Unavailable,
}

/// What a page tells the window.
#[derive(Clone, PartialEq, Eq)]
pub enum PageEvent {
    /// Something on the page was clicked: a list, a sheet or a process to open.
    Opened(Open),
    /// A card on a board was asked to move to another column.
    Moved {
        /// The card that was asked to move. Its `row` is the key of its table row.
        card: Box<BoardCard>,
        /// The table behind the cards.
        table: String,
        /// The column of the table that holds the value.
        column: String,
        /// The value of the column the card goes to.
        value: String,
        /// The name of the column the card goes to, as the board shows it.
        column_name: String,
    },
    /// An action on the page was asked to run.
    Act {
        /// The block's place in the page.
        index: usize,
        /// The action's name without `act_`.
        act: String,
    },
    /// An action that writes on WhatsApp was clicked: open the chat or the template.
    WhatsApp(ActionWhatsApp),
    /// An action with an email was clicked: open the writing window with what it fills in.
    WriteEmail(crate::mail_write::MailDraft),
}

/// The switch that picks one chart block's period, kept across reads of the page.
struct PeriodSwitch {
    /// The block's place on the page.
    index: usize,
    segmented: Entity<Segmented>,
    _event: Subscription,
}

/// One page of a workspace, drawn under its title.
pub struct PageView {
    state: State,
    /// Where the page is scrolled to. Held here so the place is kept while the page is
    /// read again.
    scroll: ScrollHandle,
    /// The board views, in the order their blocks stand on the page.
    boards: Vec<Entity<BoardView>>,
    /// Keeps each board's events connected to this page.
    _board_events: Vec<Subscription>,
    /// The calendar views, in the order their blocks stand on the page.
    calendars: Vec<Entity<CalendarView>>,
    /// Keeps each calendar's events connected to this page.
    _calendar_events: Vec<Subscription>,
    /// The workspace's day the calendars were last made with, as `YYYY-MM-DD`.
    calendar_day: Option<String>,
    /// The timeline views, in the order their blocks stand on the page.
    timelines: Vec<Entity<PageTimeline>>,
    /// Keeps each timeline's events connected to this page.
    _timeline_events: Vec<Subscription>,
    /// The action blocks whose action is running right now, by block place.
    running_actions: HashSet<usize>,
    /// The period chosen on each chart block, by block place.
    chosen_periods: HashMap<usize, String>,
    /// The period switches of the charts on the page, in the order of their blocks.
    period_switches: Vec<PeriodSwitch>,
    /// The room the page itself has on screen.
    room: Room,
}

impl EventEmitter<PageEvent> for PageView {}

impl PageView {
    /// A page that shows nothing yet, being read for the first time.
    pub fn new() -> Self {
        Self {
            state: State::Reading,
            scroll: ScrollHandle::new(),
            boards: Vec::new(),
            _board_events: Vec::new(),
            calendars: Vec::new(),
            _calendar_events: Vec::new(),
            calendar_day: None,
            timelines: Vec::new(),
            _timeline_events: Vec::new(),
            running_actions: HashSet::new(),
            chosen_periods: HashMap::new(),
            period_switches: Vec::new(),
            room: Room::new(),
        }
    }

    /// Starts the action on the block at `index`, switched off until it finishes.
    fn start_action(&mut self, index: usize, act: String, cx: &mut Context<Self>) {
        if !self.running_actions.insert(index) {
            return;
        }
        cx.notify();
        cx.emit(PageEvent::Act { index, act });
    }

    /// Switches the action on the block at `index` back on once it has finished.
    pub fn finish_action(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.running_actions.remove(&index) {
            cx.notify();
        }
    }

    /// Shows what was read. A page already on screen keeps its place.
    pub fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        self.show_on_day(page, None, cx);
    }

    /// Shows what was read, with `today` as the workspace's day (`YYYY-MM-DD`) for its
    /// calendars. A page already on screen keeps its place.
    pub fn show_on_day(&mut self, page: Page, today: Option<&str>, cx: &mut Context<Self>) {
        self.show_boards(&page, cx);
        self.show_calendars(&page, today, cx);
        self.show_period_switches(&page, cx);
        show_timelines(
            &mut self.timelines,
            &mut self._timeline_events,
            &page,
            today,
            cx,
        );
        self.state = State::Shown(page);
        cx.notify();
    }

    /// Gives each chart with two or more periods the switch that picks its period.
    fn show_period_switches(&mut self, page: &Page, cx: &mut Context<Self>) {
        self.period_switches.clear();
        for (index, block) in page.rows.iter().flatten().enumerate() {
            let Block::Chart { periods, .. } = block else {
                continue;
            };
            if periods.len() < 2 {
                continue;
            }
            let names: Vec<String> = periods.iter().map(|period| period.name.clone()).collect();
            let chosen = self
                .chosen_periods
                .get(&index)
                .filter(|name| names.contains(name))
                .cloned()
                .unwrap_or_else(|| names[0].clone());
            let choices: Vec<PickChoice> = names
                .iter()
                .map(|name| PickChoice::new(name.clone(), name.clone()))
                .collect();
            let segmented = cx.new(|cx| {
                Segmented::new(cx)
                    .with_choices(choices)
                    .with_chosen(chosen)
                    .small()
            });
            let event = cx.subscribe(
                &segmented,
                move |this: &mut PageView, _, event: &SegmentedEvent, cx| {
                    let SegmentedEvent::Picked(name) = event;
                    this.chosen_periods.insert(index, name.to_string());
                    cx.notify();
                },
            );
            self.period_switches.push(PeriodSwitch {
                index,
                segmented,
                _event: event,
            });
        }
        self.chosen_periods.retain(|index, name| {
            page.rows.iter().flatten().nth(*index).is_some_and(|block| {
                matches!(block, Block::Chart { periods, .. }
                    if periods.iter().any(|period| &period.name == name))
            })
        });
    }

    /// The period shown on the chart block at `index`, when it has two or more.
    fn chosen_period<'a>(
        &self,
        index: usize,
        periods: &'a [ChartPeriod],
    ) -> Option<(usize, &'a ChartPeriod)> {
        if periods.len() < 2 {
            return None;
        }
        let position = self
            .chosen_periods
            .get(&index)
            .and_then(|name| periods.iter().position(|period| &period.name == name))
            .unwrap_or(0);
        periods.get(position).map(|period| (position, period))
    }

    /// The switch of the chart block at `index`, when it has one.
    fn period_switch(&self, index: usize) -> Option<Entity<Segmented>> {
        self.period_switches
            .iter()
            .find(|switch| switch.index == index)
            .map(|switch| switch.segmented.clone())
    }

    /// Gives each board block the view that shows it, keeping the views already made and
    /// giving them the new blocks instead of making them again.
    fn show_boards(&mut self, page: &Page, cx: &mut Context<Self>) {
        let mut blocks: Vec<(Block, Option<f32>)> = Vec::new();
        for (row_index, row) in page.rows.iter().enumerate() {
            for (block_index, block) in row.iter().enumerate() {
                if matches!(block, Block::Board { .. }) {
                    let width = page
                        .layout_of(row_index, block_index)
                        .and_then(|layout| layout.column_width_px());
                    blocks.push((block.clone(), width));
                }
            }
        }
        let kept = blocks.len().min(self.boards.len());
        for (index, (block, column_width)) in blocks.iter().take(kept).enumerate() {
            self.boards[index].update(cx, |board, cx| {
                board.set_column_width(*column_width);
                board.show(block.clone(), cx);
            });
        }
        if blocks.len() < self.boards.len() {
            self.boards.truncate(blocks.len());
            self._board_events.truncate(blocks.len());
        }
        for (block, column_width) in blocks.into_iter().skip(kept) {
            let board = cx.new(|cx| {
                let mut board = BoardView::new(block, cx);
                board.set_column_width(column_width);
                board
            });
            let events = cx.subscribe(&board, |this: &mut PageView, _, event: &BoardEvent, cx| {
                this.board_event(event, cx);
            });
            self.boards.push(board);
            self._board_events.push(events);
        }
    }

    /// Takes what a board tells the page.
    fn board_event(&mut self, event: &BoardEvent, cx: &mut Context<Self>) {
        match event {
            BoardEvent::Opened(at) => {
                cx.emit(PageEvent::Opened(Open::Sheet {
                    sheet: at.kind.clone(),
                    key: at.key.clone(),
                }));
            }
            BoardEvent::Moved {
                card,
                table,
                column,
                value,
            } => {
                let column_name = self
                    .board_column_name(table, column, value)
                    .unwrap_or_else(|| value.clone());
                cx.emit(PageEvent::Moved {
                    card: card.clone(),
                    table: table.clone(),
                    column: column.clone(),
                    value: value.clone(),
                    column_name,
                });
            }
            // A page gives its board all its cards; there is no more to read.
            BoardEvent::ShowMore { .. } => {}
        }
    }

    /// The name the board shows for the column with `value`, on the board whose move
    /// writes `table` and `column`.
    fn board_column_name(&self, table: &str, column: &str, value: &str) -> Option<String> {
        let State::Shown(page) = &self.state else {
            return None;
        };
        for block in page.rows.iter().flatten() {
            if let Block::Board {
                columns,
                move_to: Some(mv),
                ..
            } = block
                && mv.table == table
                && mv.column == column
                && let Some(found) = columns.iter().find(|entry| entry.value == value)
            {
                return Some(found.name.clone());
            }
        }
        None
    }

    /// Gives each calendar block the view that shows it, keeping the views already made
    /// and giving them the new blocks instead of making them again. A new workspace day
    /// makes them again so that they show its day.
    fn show_calendars(&mut self, page: &Page, today: Option<&str>, cx: &mut Context<Self>) {
        let day = today.unwrap_or("");
        if self.calendar_day.as_deref() != Some(day) {
            self.calendars.clear();
            self._calendar_events.clear();
            self.calendar_day = Some(day.to_string());
        }
        let mut blocks: Vec<(Block, Option<usize>)> = Vec::new();
        for (row_index, row) in page.rows.iter().enumerate() {
            for (block_index, block) in row.iter().enumerate() {
                if matches!(block, Block::Calendar { .. }) {
                    let weeks = page
                        .layout_of(row_index, block_index)
                        .and_then(|layout| layout.weeks());
                    blocks.push((block.clone(), weeks));
                }
            }
        }
        let kept = blocks.len().min(self.calendars.len());
        for (index, (block, weeks)) in blocks.iter().take(kept).enumerate() {
            self.calendars[index].update(cx, |calendar, cx| {
                calendar.set_weeks(*weeks);
                calendar.set_block(block, cx);
            });
        }
        if blocks.len() < self.calendars.len() {
            self.calendars.truncate(blocks.len());
            self._calendar_events.truncate(blocks.len());
        }
        for (block, weeks) in blocks.into_iter().skip(kept) {
            let calendar = cx.new(|cx| {
                let mut calendar = CalendarView::new(&block, day, cx);
                calendar.set_weeks(weeks);
                calendar
            });
            let events = cx.subscribe(
                &calendar,
                |this: &mut PageView, _, event: &CalendarEvent, cx| {
                    this.calendar_event(event, cx);
                },
            );
            self.calendars.push(calendar);
            self._calendar_events.push(events);
        }
    }

    /// Takes what a calendar tells the page.
    fn calendar_event(&mut self, event: &CalendarEvent, cx: &mut Context<Self>) {
        match event {
            CalendarEvent::Opened(at) => {
                cx.emit(PageEvent::Opened(Open::Sheet {
                    sheet: at.kind.clone(),
                    key: at.key.clone(),
                }));
            }
            CalendarEvent::AddOn { .. }
            | CalendarEvent::Moved { .. }
            | CalendarEvent::ShowMore { .. } => {}
        }
    }

    /// Says there is no such page. A page already on screen stays as it is.
    pub fn miss(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.state, State::Shown(_)) {
            self.state = State::Unavailable;
        }
        cx.notify();
    }

    /// Says the page could not be read. A page already on screen stays as it is.
    pub fn fail(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.state, State::Shown(_)) {
            self.state = State::Unavailable;
        }
        cx.notify();
    }

    /// Shows nothing while another page is opened.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.state = State::Reading;
        self.scroll = ScrollHandle::new();
        self.boards.clear();
        self._board_events.clear();
        self.calendars.clear();
        self._calendar_events.clear();
        self.calendar_day = None;
        self.timelines.clear();
        self._timeline_events.clear();
        self.running_actions.clear();
        self.chosen_periods.clear();
        self.period_switches.clear();
        cx.notify();
    }

    /// The page's blocks while a page is on screen.
    pub fn shown_page(&self) -> Option<&Page> {
        match &self.state {
            State::Shown(page) => Some(page),
            State::Reading | State::Unavailable => None,
        }
    }

    /// Scrolls the page by `steps` presses of Up (negative) or Down (positive).
    pub fn scroll_step(&mut self, steps: isize, cx: &mut Context<Self>) {
        let by = steps as f32 * SCROLL_STEP;
        let y = self.scroll.offset().y - px(by);
        self.set_scroll_y(y, cx);
    }

    /// Scrolls the page a screenful down, or up when `down` is false, keeping 40 in view.
    pub fn scroll_page(&mut self, down: bool, cx: &mut Context<Self>) {
        let height = f32::from(self.scroll.bounds().size.height);
        let by = (height - SCROLL_STEP).max(0.0);
        let delta = if down { px(by) } else { px(-by) };
        let y = self.scroll.offset().y - delta;
        self.set_scroll_y(y, cx);
    }

    /// Scrolls the page to its top, or with `last` to its bottom.
    pub fn scroll_to_end(&mut self, last: bool, cx: &mut Context<Self>) {
        let y = if last {
            -self.scroll.max_offset().y
        } else {
            px(0.0)
        };
        self.set_scroll_y(y, cx);
    }

    /// Puts the scroll at `y`, kept between the top and the bottom of the page.
    fn set_scroll_y(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let top = -self.scroll.max_offset().y;
        let y = y.max(top).min(px(0.0));
        self.scroll.set_offset(point(px(0.0), y));
        cx.notify();
    }

    /// The first board on the page, for the picture tool to put the keys on.
    pub fn first_board_for_scene(&self) -> Option<Entity<BoardView>> {
        self.boards.first().cloned()
    }

    /// Chooses the period `name` on the chart block at `index`, for the picture tool.
    /// Returns whether the chart has that period.
    pub fn choose_period_for_scene(
        &mut self,
        index: usize,
        name: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let State::Shown(page) = &self.state else {
            return false;
        };
        let page = page.clone();
        let has = page.rows.iter().flatten().nth(index).is_some_and(|block| {
            matches!(
                block,
                Block::Chart { periods, .. }
                    if periods.len() >= 2 && periods.iter().any(|period| period.name == name)
            )
        });
        if !has {
            return false;
        }
        self.chosen_periods.insert(index, name.to_string());
        self.show_period_switches(&page, cx);
        cx.notify();
        true
    }

    /// The name of the period the chart block at `index` shows, for the picture tool.
    pub fn chosen_period_for_scene(&self, index: usize) -> Option<String> {
        let State::Shown(page) = &self.state else {
            return None;
        };
        let Block::Chart { periods, .. } = page.rows.iter().flatten().nth(index)? else {
            return None;
        };
        self.chosen_period(index, periods)
            .map(|(_, period)| period.name.clone())
    }

    /// Starts the action block at `index` when it asks nothing, for the picture tool.
    /// Returns whether the action was started.
    pub fn run_action_for_scene(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        let Some(Block::Action {
            act, email, ask, ..
        }) = self
            .shown_page()
            .and_then(|page| page.rows.iter().flatten().nth(index))
        else {
            return false;
        };
        if email.is_some() || !ask.is_empty() || act.is_empty() {
            return false;
        }
        let act = act.clone();
        self.start_action(index, act, cx);
        true
    }
}

impl Default for PageView {
    fn default() -> Self {
        Self::new()
    }
}

/// The room a block draws its contents in, without a box around it.
fn frame(content: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .w_full()
        .child(content)
}

/// What the page knows about one block besides the block itself.
struct BlockPlace<'a> {
    /// The board view showing the block, when it is a board.
    board: Option<&'a Entity<BoardView>>,
    /// The calendar view showing the block, when it is a calendar.
    calendar: Option<&'a Entity<CalendarView>>,
    /// The timeline view showing the block, when it is a timeline.
    timeline: Option<&'a Entity<PageTimeline>>,
    /// Whether the block's action is running right now.
    action_running: bool,
    /// The height the block's layout gives it, when it gives one.
    height: Option<f32>,
    /// The most rows a short list draws, when the block's layout gives one.
    max_rows: Option<usize>,
    /// Which period a chart block shows, when it has two or more.
    chart_period: Option<usize>,
    /// The switch that picks a chart block's period, when it has one.
    chart_switch: Option<Entity<Segmented>>,
}

/// One block, as wide as the others of its row and as tall as the tallest of them.
fn block_cell(
    block: &Block,
    index: usize,
    place: BlockPlace,
    colors: ThemeColors,
    cx: &mut Context<PageView>,
) -> AnyElement {
    let BlockPlace {
        board,
        calendar,
        timeline,
        action_running,
        height,
        max_rows,
        chart_period,
        chart_switch,
    } = place;
    match block {
        Block::Number {
            label,
            value,
            note,
            tone,
            opens,
        } => {
            let mut tile = NumberTile::new(("page-number", index), label.clone(), value.clone());
            if let Some(note) = note {
                tile = tile.note(note.clone());
            }
            if let Some(tone) = tone {
                tile = tile.tone(match tone {
                    Tone::Good => TileTone::Good,
                    Tone::Bad => TileTone::Bad,
                });
            }
            let cell = div().flex().flex_row().items_stretch().flex_1().min_w_0();
            match opens {
                Some(open) => {
                    let pointer_open = open.clone();
                    let enter_open = open.clone();
                    let tile = tile.on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(PageEvent::Opened(pointer_open.clone()))
                    }));
                    cell.id(("page-number-open", index))
                        .on_action(cx.listener(move |_, _: &OpenRow, _, cx| {
                            cx.emit(PageEvent::Opened(enter_open.clone()))
                        }))
                        .child(tile)
                        .into_any_element()
                }
                None => cell.child(tile).into_any_element(),
            }
        }
        Block::Progress {
            label,
            done,
            of,
            note,
        } => {
            let mut bar = ProgressBar::new(
                label.clone(),
                done.as_f64().unwrap_or(0.0),
                of.as_f64().unwrap_or(0.0),
            )
            .id(("page-progress", index));
            if let Some(note) = note {
                bar = bar.note(note.clone());
            }
            frame(bar).into_any_element()
        }
        Block::Chart {
            shape,
            title,
            labels,
            series,
            format,
            stacked,
            sideways,
            target,
            colors: chart_colors,
            opens,
            opens_each,
            periods,
            ..
        } => chart_block(
            index,
            *shape,
            title.clone(),
            labels,
            series,
            chart_colors,
            format.as_deref(),
            target.as_ref(),
            *stacked,
            *sideways,
            opens.as_ref(),
            opens_each,
            periods,
            chart_period,
            chart_switch,
            height.unwrap_or(TALL_BLOCK_HEIGHT),
            colors,
            cx,
        ),
        Block::Rows { title, rows, opens } => {
            let mut heading = div()
                .id(("page-rows-heading", index))
                .flex()
                .items_baseline()
                .gap(px(6.0))
                .w_full()
                .child(
                    div()
                        .text_strong()
                        .text_color(colors.ink)
                        .child(title.clone()),
                )
                .child(
                    div()
                        .text_meta()
                        .text_color(colors.soft)
                        .child(rows.len().to_string()),
                );
            if let Some(open) = opens {
                let pointer_open = open.clone();
                let enter_open = open.clone();
                heading = heading
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .rounded(px(4.0))
                    .hover(move |style| style.bg(colors.hover))
                    .focus(move |style| style.bg(colors.hover))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(PageEvent::Opened(pointer_open.clone()))
                    }))
                    .on_action(cx.listener(move |_, _: &OpenRow, _, cx| {
                        cx.emit(PageEvent::Opened(enter_open.clone()))
                    }));
            }
            let mut content = div().flex().flex_col().w_full().min_w_0().child(heading);
            if rows.is_empty() {
                content = content.child(
                    div()
                        .mt(px(8.0))
                        .text_body()
                        .text_color(colors.soft)
                        .child("Nothing here."),
                );
            } else {
                let mut list = div().flex().flex_col().w_full().min_w_0().mt(px(8.0));
                let shown = max_rows.map_or(rows.len(), |most| rows.len().min(most));
                for (row_number, row) in rows.iter().take(shown).enumerate() {
                    let open = match (&row.sheet, &row.key) {
                        (Some(sheet), Some(key)) => Some(Open::Sheet {
                            sheet: sheet.clone(),
                            key: key.clone(),
                        }),
                        _ => None,
                    };
                    let mut line = div()
                        .id(("page-rows-row", index * 1000 + row_number))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(16.0))
                        .h(px(34.0))
                        .border_t_1()
                        .border_color(colors.line)
                        .text_body()
                        .text_color(colors.ink)
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .flex_grow(1.2)
                                .flex_shrink(1.0)
                                .flex_basis(relative(0.0))
                                .min_w(px(120.0))
                                .text_strong()
                                .text_color(colors.ink)
                                .child(row.name.clone()),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .flex_grow(2.4)
                                .flex_shrink(1.0)
                                .flex_basis(relative(0.0))
                                .text_color(colors.soft)
                                .child(row.detail.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .w(px(88.0))
                                .truncate()
                                .text_right()
                                .text_color(colors.ink)
                                .child(row.amount.clone()),
                        );
                    if let Some(open) = open {
                        let pointer_open = open.clone();
                        let enter_open = open.clone();
                        line = line
                            .focusable()
                            .tab_stop(true)
                            .cursor_pointer()
                            .hover(move |style| style.bg(colors.hover))
                            .focus(move |style| style.bg(colors.hover))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(PageEvent::Opened(pointer_open.clone()))
                            }))
                            .on_action(cx.listener(move |_, _: &OpenRow, _, cx| {
                                cx.emit(PageEvent::Opened(enter_open.clone()))
                            }));
                    }
                    list = list.child(line);
                }
                content = content.child(list);
            }
            frame(content)
                .when_some(height, |this, height| this.h(px(height)).overflow_hidden())
                .into_any_element()
        }
        Block::Text { heading, body } => {
            let mut content = div().flex().flex_col().w_full().min_w_0();
            if let Some(heading) = heading {
                content = content.child(
                    div()
                        .text_strong()
                        .text_color(colors.ink)
                        .child(heading.clone()),
                );
            }
            if let Some(body) = body {
                content = content.child(
                    div()
                        .when(heading.is_some(), |this| this.mt(px(4.0)))
                        .text_body()
                        .text_color(colors.ink)
                        .child(body.clone()),
                );
            }
            frame(content).into_any_element()
        }
        Block::Board { .. } => {
            let height = height.unwrap_or(BOARD_BLOCK_HEIGHT);
            match board {
                Some(board) => frame(board.clone().cached(block_style()))
                    .h(px(height))
                    .into_any_element(),
                None => frame(div()).h(px(height)).into_any_element(),
            }
        }
        Block::Calendar { .. } => {
            let height = height.unwrap_or(CALENDAR_BLOCK_HEIGHT);
            match calendar {
                Some(calendar) => frame(calendar.clone().cached(block_style()))
                    .h(px(height))
                    .into_any_element(),
                None => frame(div()).h(px(height)).into_any_element(),
            }
        }
        Block::Timeline { .. } => {
            let height = height.unwrap_or(CALENDAR_BLOCK_HEIGHT);
            match timeline {
                Some(timeline) => frame(timeline.clone().cached(block_style()))
                    .h(px(height))
                    .into_any_element(),
                None => frame(div()).h(px(height)).into_any_element(),
            }
        }
        Block::Action {
            label,
            act,
            email,
            whatsapp,
            ask,
        } => {
            let writes = match (email, whatsapp) {
                (Some(email), _) => {
                    let draft = crate::sheet_emails::draft_of_email(email);
                    Some((icons::MAIL, PageEvent::WriteEmail(draft)))
                }
                (None, Some(whom)) => {
                    Some((icons::MESSAGE_CIRCLE, PageEvent::WhatsApp(whom.clone())))
                }
                (None, None) => None,
            };
            if let Some((icon, opens)) = writes {
                let click_opens = opens.clone();
                let button = Button::new(("page-action", index), label.clone())
                    .icon(icon)
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(click_opens.clone())));
                let cell = div()
                    .id(("page-action-open", index))
                    .flex()
                    .flex_row()
                    .w_full()
                    .min_w_0()
                    .child(button)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .rounded(px(6.0))
                    .focus(move |style| style.bg(colors.hover))
                    .on_action(cx.listener(move |_, _: &OpenRow, _, cx| cx.emit(opens.clone())));
                return frame(cell).into_any_element();
            }
            if !ask.is_empty() {
                let button = Button::new(("page-action", index), label.clone()).disabled(true);
                return frame(div().flex().flex_row().w_full().min_w_0().child(button))
                    .into_any_element();
            }
            let disabled = action_running;
            let click_act = act.clone();
            let enter_act = act.clone();
            let button = Button::new(("page-action", index), label.clone())
                .disabled(disabled)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_action(index, click_act.clone(), cx);
                }));
            let mut cell = div()
                .id(("page-action-open", index))
                .flex()
                .flex_row()
                .w_full()
                .min_w_0()
                .child(button);
            if !disabled {
                cell = cell
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .rounded(px(6.0))
                    .focus(move |style| style.bg(colors.hover))
                    .on_action(cx.listener(move |this, _: &OpenRow, _, cx| {
                        this.start_action(index, enter_act.clone(), cx);
                    }));
            }
            frame(cell).into_any_element()
        }
    }
}

impl Render for PageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .id("page-view")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .size_full()
            .child(self.room.probe(cx.entity().downgrade()));
        let colors = cx.theme().colors;
        match &self.state {
            State::Reading => root.child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .pt(px(BLOCK_PAD_TOP))
                    .pr(px(140.0))
                    .pb(px(BLOCK_PAD_BOTTOM))
                    .pl(px(BLOCK_PAD_SIDE))
                    .border_t_1()
                    .border_color(colors.line)
                    .child(
                        div()
                            .flex_none()
                            .mt(px(4.0))
                            .child(WorkingRing::new(WorkingRingSize::Small)),
                    )
                    .child(
                        div()
                            .text_body()
                            .text_color(colors.soft)
                            .child("Opening the page."),
                    ),
            ),
            State::Unavailable => root.child(
                div()
                    .pt(px(BLOCK_PAD_TOP))
                    .px(px(BLOCK_PAD_SIDE))
                    .pb(px(BLOCK_PAD_BOTTOM))
                    .border_t_1()
                    .border_color(colors.line)
                    .text_body()
                    .text_color(colors.soft)
                    .child("This page could not be shown."),
            ),
            State::Shown(page) => {
                if page.rows.is_empty() {
                    return root.child(
                        EmptyState::new("page-empty", "This page is empty.")
                            .hint("Ask below for what you want to see here.")
                            .centered(),
                    );
                }
                let available = self.room.width(window).max(0.0);
                let row_lines: Vec<Vec<(usize, usize)>> = page
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(row_index, row)| {
                        let widths: Vec<f32> = row
                            .iter()
                            .enumerate()
                            .map(|(block_index, block)| {
                                page.layout_of(row_index, block_index)
                                    .and_then(|layout| layout.width_px())
                                    .unwrap_or(least_width(block))
                            })
                            .collect();
                        lines_of_widths(&widths, available)
                    })
                    .collect();
                let total_lines: usize = row_lines.iter().map(Vec::len).sum();
                let mut rows = Vec::new();
                let mut index = 0usize;
                let mut line_index = 0usize;
                let mut board_index = 0usize;
                let mut calendar_index = 0usize;
                let mut timeline_index = 0usize;
                for (row_index, row) in page.rows.iter().enumerate() {
                    let mut lines = Vec::new();
                    for &(start, end) in &row_lines[row_index] {
                        let mut line = div()
                            .flex()
                            .flex_row()
                            .items_stretch()
                            .w_full()
                            .min_w_0()
                            .when(line_index + 1 < total_lines, |this| {
                                this.border_b_1().border_color(colors.line)
                            });
                        for (offset, block) in row[start..end].iter().enumerate() {
                            let block_index = start + offset;
                            let layout = page
                                .layout_of(row_index, block_index)
                                .cloned()
                                .unwrap_or_default();
                            let board = if matches!(block, Block::Board { .. }) {
                                let board = self.boards.get(board_index);
                                board_index += 1;
                                board
                            } else {
                                None
                            };
                            let calendar = if matches!(block, Block::Calendar { .. }) {
                                let calendar = self.calendars.get(calendar_index);
                                calendar_index += 1;
                                calendar
                            } else {
                                None
                            };
                            let timeline = if matches!(block, Block::Timeline { .. }) {
                                let timeline = self.timelines.get(timeline_index);
                                timeline_index += 1;
                                timeline
                            } else {
                                None
                            };
                            let action_running = self.running_actions.contains(&index);
                            let (chart_period, chart_switch) = match block {
                                Block::Chart { periods, .. } => (
                                    self.chosen_period(index, periods).map(|(place, _)| place),
                                    self.period_switch(index),
                                ),
                                _ => (None, None),
                            };
                            let mut cell = div()
                                .flex()
                                .flex_row()
                                .min_w_0()
                                .pt(px(BLOCK_PAD_TOP))
                                .pb(px(BLOCK_PAD_BOTTOM))
                                .px(px(BLOCK_PAD_SIDE))
                                .when(offset > 0, |this| {
                                    this.border_l_1().border_color(colors.line)
                                });
                            cell = match layout.width_px() {
                                Some(width) => cell.flex_none().w(px(width)),
                                None => cell
                                    .flex_grow(layout.grow_share())
                                    .flex_shrink(1.0)
                                    .flex_basis(relative(0.0))
                                    .min_w(px(least_width(block).min(available))),
                            };
                            line = line.child(cell.child(block_cell(
                                block,
                                index,
                                BlockPlace {
                                    board,
                                    calendar,
                                    timeline,
                                    action_running,
                                    height: layout.height_px(),
                                    max_rows: layout.max_rows(),
                                    chart_period,
                                    chart_switch,
                                },
                                colors,
                                cx,
                            )));
                            index += 1;
                        }
                        lines.push(line);
                        line_index += 1;
                    }
                    rows.push(div().flex().flex_col().w_full().children(lines));
                }
                root.child(div().flex().flex_col().flex_none().w_full().children(rows))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::lines_of_widths;

    /// A row wraps onto more lines when a block would be narrower than 240.
    #[test]
    fn a_row_wraps_when_its_blocks_would_be_narrow() {
        let even = |count: usize| vec![240.0; count];
        assert_eq!(lines_of_widths(&even(4), 1440.0 - 48.0), vec![(0, 4)]);
        assert_eq!(
            lines_of_widths(&even(4), 640.0 - 48.0),
            vec![(0, 2), (2, 4)]
        );
        assert_eq!(
            lines_of_widths(&even(3), 640.0 - 48.0),
            vec![(0, 2), (2, 3)]
        );
        assert_eq!(lines_of_widths(&even(2), 512.0), vec![(0, 2)]);
        assert_eq!(lines_of_widths(&even(2), 495.0), vec![(0, 1), (1, 2)]);
        // A narrow fixed block leaves room for a wider neighbour beside it.
        assert_eq!(lines_of_widths(&[200.0, 400.0], 620.0), vec![(0, 2)]);
        assert_eq!(
            lines_of_widths(&[200.0, 400.0], 615.0),
            vec![(0, 1), (1, 2)]
        );
    }
}
