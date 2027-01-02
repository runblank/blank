//! The page of the actions that run at a time of their own: what runs, what waits for its
//! time and what is done, with one of them opened beside them.

mod change_time;
pub(crate) mod opened;
mod parts;

use std::time::Duration;

use blank_protocol::{
    ScheduledAction, ScheduledOf, ScheduledPart, ScheduledPlace, ScheduledRow, ScheduledRows,
    ScheduledState,
};
use blank_theme::ActiveTheme;
use blank_ui::{
    Button, Mark, MarkKind, RowMenu, RowMenuEvent, RowMenuItem, RunningRing, TextStyles,
    motion::Appear,
};
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    Pixels, Point, Render, ScrollHandle, Subscription, Task, Window, div, point, prelude::*, px,
};

use crate::{
    action_time::ActionClock,
    room::Room,
    side_list::{ListMotion, ROW_MARK, SideRow, first_draw, group_title, side_width},
    store::{Store, StoreEvent},
    store_scheduled::ActionStep,
    whatsapp::parts::{FindEvent, FindField, FindKey, popup_under, pressed_at, when::unix_now},
};
use change_time::{ChangeTime, ChangeTimeEvent};
use opened::{how_it_stands, progress_line, progress_words, running_since, what_it_does};
use parts::{Drawn, PAGE, PARTS, PartRows, Parts};

/// How far above and below what is in sight rows are drawn too.
const NEAR: f32 = 300.0;
/// How many rows are read at once at most when many are read again.
const MANY: usize = 500;
/// How near the end of the rows the next page is read.
const AHEAD: f32 = 1000.0;
/// When the button shows that a decision is still under way.
const SLOW_AFTER: Duration = Duration::from_millis(300);
/// What is said when a decision didn't reach the workspace.
const NOT_DONE: &str = "Blank could not do this. Nothing was changed.";

/// What the page tells the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduledEvent {
    /// Something was done that `back` takes back. The words say what.
    Done {
        id: i64,
        words: String,
        back: ActionStep,
    },
    /// Something was not done. The words say why.
    Refused(String),
}

impl EventEmitter<ScheduledEvent> for ScheduledView {}

/// The calendar under "Change time" with what listens to it.
struct Changing {
    id: i64,
    view: Entity<ChangeTime>,
    /// What had the keyboard before.
    from: Option<FocusHandle>,
    _events: Subscription,
}

/// The page of the actions that run at a time of their own.
pub struct ScheduledView {
    store: Option<Entity<Store>>,
    _news: Option<Subscription>,
    find: Entity<FindField>,
    _find: Subscription,
    menu: Entity<RowMenu>,
    _menu: Subscription,
    /// The rows, once they were read, with the words they were searched with.
    parts: Parts,
    found: Option<String>,
    /// Whether something changed since the rows were read.
    stale: bool,
    reading: Option<Task<()>>,
    more: Option<Task<()>>,
    /// The action that is opened, and all of it once it was read.
    opened: Option<i64>,
    action: Option<ScheduledAction>,
    opening: Option<Task<()>>,
    /// The action a decision is under way for, and whether that takes longer than a moment.
    deciding: Option<i64>,
    slow: bool,
    changing: Option<Changing>,
    /// Where the calendar was closed by a press, so that the same press doesn't open it.
    closed_at: Option<Point<Pixels>>,
    /// The action drawn last and how it stood, and how often its button changed.
    shown: Option<(i64, ScheduledState)>,
    button_turn: u64,
    /// The keyboard on that button. It stays there when another one takes its place.
    button_focus: FocusHandle,
    scroll: ScrollHandle,
    motion: ListMotion<ScheduledPart>,
    room: Room,
    _clock: Task<()>,
}

impl ScheduledView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| {
            let find = FindField::new("Search", window, cx);
            find.without_cross().with_tab_stop(cx)
        });
        let find_events = cx.subscribe(&find, |this, _, event, cx| match event {
            FindEvent::Changed => this.read_again(cx),
            FindEvent::Key(FindKey::Down) => this.move_cursor(1, cx),
            FindEvent::Key(FindKey::Up) => this.move_cursor(-1, cx),
            FindEvent::Key(FindKey::Enter) => {}
        });
        let items = vec![
            RowMenuItem::new("Run now"),
            RowMenuItem::new("Cancel action").dangerous(),
        ];
        let menu = cx.new(|cx| RowMenu::new(items, cx).short());
        let menu_events = cx.subscribe(&menu, |this, _, event, cx| match event {
            RowMenuEvent::Taken(0) => this.decide(ActionStep::Run, cx),
            RowMenuEvent::Taken(_) => this.decide(ActionStep::Cancel, cx),
        });
        Self {
            store: None,
            _news: None,
            find,
            _find: find_events,
            menu,
            _menu: menu_events,
            parts: Parts::default(),
            found: None,
            stale: true,
            reading: None,
            more: None,
            opened: None,
            action: None,
            opening: None,
            deciding: None,
            slow: false,
            changing: None,
            closed_at: None,
            shown: None,
            button_turn: 0,
            button_focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            motion: ListMotion::default(),
            room: Room::new(),
            _clock: keep_words_right(cx),
        }
    }

    /// The store the page reads through.
    pub fn set_store(&mut self, store: Entity<Store>, cx: &mut Context<Self>) {
        self._news = Some(cx.subscribe(&store, |this, _, event, cx| {
            if matches!(event, StoreEvent::Changed | StoreEvent::Scheduled) {
                this.read_again(cx);
            }
        }));
        self.store = Some(store);
        self.read_again(cx);
    }

    /// Forgets what was read, as when the window goes to another workspace.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.find.update(cx, |find, cx| find.set_words("", cx));
        self.parts = Parts::default();
        self.found = None;
        self.stale = true;
        self.reading = None;
        self.more = None;
        self.opened = None;
        self.action = None;
        self.opening = None;
        self.deciding = None;
        self.changing = None;
        cx.notify();
    }

    /// Reads what is shown again as soon as the page is drawn.
    fn read_again(&mut self, cx: &mut Context<Self>) {
        self.stale = true;
        cx.notify();
    }

    fn words(&self, cx: &App) -> String {
        self.find.read(cx).words(cx).to_string()
    }

    /// Reads the first rows of every part and the opened action. Further rows that are known
    /// are only read again when something changed among them.
    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let words = self.words(cx);
        let store = store.read(cx);
        let firsts = PARTS.map(|part| ask(store, part, &words, None, PAGE, cx));
        let [Some(running), Some(scheduled), Some(completed)] = firsts else {
            return;
        };
        let opened = self.opened;
        let action = opened.and_then(|id| store.scheduled_action(id, cx));
        self.stale = false;
        self.reading = Some(cx.spawn(async move |this, cx| {
            let firsts = (running.await, scheduled.await, completed.await);
            let action = match action {
                Some(action) => action.await.ok(),
                None => None,
            };
            if let (Ok(running), Ok(scheduled), Ok(completed)) = firsts {
                let firsts = [running, scheduled, completed];
                let again = this.update(cx, |this, cx| {
                    if let (Some(id), Some(action)) = (opened, action) {
                        this.take_action(id, action, cx);
                    }
                    this.take_firsts(&words, firsts, cx)
                });
                for (part, known) in again.unwrap_or_default() {
                    let rows = read_to(&this, part, &words, known, cx).await;
                    this.update(cx, |this, cx| this.take_part(part, rows, cx))
                        .ok();
                }
            }
            this.update(cx, |this, cx| {
                this.reading = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Takes the first rows of every part. Gives the parts of which more has to be read
    /// again, each with how many of its rows are known.
    fn take_firsts(
        &mut self,
        words: &str,
        firsts: [ScheduledRows; 3],
        cx: &mut Context<Self>,
    ) -> Vec<(ScheduledPart, usize)> {
        let anew = self.found.as_deref() != Some(words);
        let held = self.held_row();
        let mut again = Vec::new();
        for (part, rows) in PARTS.into_iter().zip(firsts) {
            let known = self.parts.part_mut(part);
            if anew {
                *known = PartRows::default();
                known.add(rows);
                continue;
            }
            let before = known.rows.len();
            let fits = known.take_first(rows);
            // A move to another time changes neither the first rows nor how many there are.
            let may_move = part != ScheduledPart::Completed && before > PAGE as usize;
            if !fits || may_move {
                again.push((part, before.min(self.needed(part))));
            }
        }
        if anew {
            self.found = Some(words.to_string());
            self.more = None;
            self.scroll.set_offset(point(px(0.0), px(0.0)));
            self.motion.start_anew();
        } else {
            self.hold(held);
        }
        self.pick_one(cx);
        cx.notify();
        again
    }

    /// How many rows of `part` are needed for what is in sight and a page below it. The
    /// others are read when somebody scrolls there.
    fn needed(&self, part: ScheduledPart) -> usize {
        let last = self.parts.row_at(self.sight().end);
        let rows = self.parts.rows().take(last + 1);
        rows.filter(|(of, _)| *of == part).count() + PAGE as usize
    }

    fn take_part(&mut self, part: ScheduledPart, rows: Option<PartRows>, cx: &mut Context<Self>) {
        if let Some(rows) = rows {
            let held = self.held_row();
            *self.parts.part_mut(part) = rows;
            self.hold(held);
            cx.notify();
        }
    }

    /// Shows these actions with the one at `opened` beside them, for pictures.
    pub fn show_for_scene(
        &mut self,
        actions: &[ScheduledAction],
        opened: usize,
        cx: &mut Context<Self>,
    ) {
        self.action = actions.get(opened).cloned();
        self.opened = self.action.as_ref().map(|action| action.row.id);
        let firsts = PARTS.map(|part| {
            let rows = actions.iter().map(|action| &action.row);
            let rows: Vec<_> = rows.filter(|row| part_of(row) == part).cloned().collect();
            let count = rows.len() as u64;
            ScheduledRows { rows, count }
        });
        self.take_firsts("", firsts, cx);
    }

    /// Opens the calendar on the time of the opened action, for pictures.
    pub fn open_change_for_scene(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_time(window, cx);
    }

    /// Takes all of the action `id`, or that it is gone.
    fn take_action(&mut self, id: i64, action: Option<ScheduledAction>, cx: &mut Context<Self>) {
        if self.opened != Some(id) {
            return;
        }
        if action.is_none() {
            self.opened = None;
        }
        self.action = action;
        cx.notify();
    }

    /// Reads the rows that follow when the end of those that are known comes near.
    fn read_on(&mut self, cx: &mut Context<Self>) {
        if self.more.is_some() || self.reading.is_some() {
            return;
        }
        let (Some(part), Some(words)) = (self.parts.unread(), self.found.clone()) else {
            return;
        };
        let after = self.parts.part(part).end();
        let Some(store) = &self.store else { return };
        let Some(asked) = ask(store.read(cx), part, &words, after, PAGE, cx) else {
            return;
        };
        self.more = Some(cx.spawn(async move |this, cx| {
            let page = asked.await;
            this.update(cx, |this, cx| {
                this.more = None;
                let Ok(page) = page else { return };
                // The rows may have been read again meanwhile and end elsewhere now.
                let rows = this.parts.part_mut(part);
                if rows.end() == after {
                    rows.add(page);
                    let known = rows.rows.iter().map(|row| row.id);
                    this.motion.know(known);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Opens an action when none is: the first that waits for its time, or else the first
    /// that runs, or else the last that is done.
    fn pick_one(&mut self, cx: &mut Context<Self>) {
        if self.opened.is_some() {
            return;
        }
        let order = [
            ScheduledPart::Scheduled,
            ScheduledPart::Running,
            ScheduledPart::Completed,
        ];
        let mut firsts = order.into_iter().map(|part| self.parts.part(part));
        if let Some(row) = firsts.find_map(|part| part.rows.first()) {
            self.open(row.id, cx);
        }
    }

    /// Opens the action `id` and reads all of it.
    fn open(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.opened == Some(id) {
            return;
        }
        self.opened = Some(id);
        self.action = None;
        self.close_change(None, cx);
        cx.notify();
        let store = self.store.as_ref();
        let Some(asked) = store.and_then(|store| store.read(cx).scheduled_action(id, cx)) else {
            return;
        };
        self.opening = Some(cx.spawn(async move |this, cx| {
            let Ok(action) = asked.await else { return };
            this.update(cx, |this, cx| {
                this.take_action(id, action, cx);
                this.pick_one(cx);
            })
            .ok();
        }));
    }

    /// The opened action as the list or its own reading shows it.
    fn opened_row(&self) -> Option<&ScheduledRow> {
        let id = self.opened?;
        let action = self.action.as_ref().filter(|action| action.row.id == id);
        action
            .map(|action| &action.row)
            .or_else(|| self.parts.find(id))
    }

    /// The action that is opened, for what the AI is told and for the keys.
    pub fn opened(&self) -> Option<i64> {
        self.opened
    }

    /// The names of the rows in sight.
    pub fn names_in_sight(&self) -> Vec<String> {
        let sight = self.sight();
        let (first, last) = (self.parts.row_at(sight.start), self.parts.row_at(sight.end));
        let rows = self.parts.rows().skip(first).take(last + 1 - first);
        rows.map(|(_, row)| row.name.clone()).collect()
    }

    /// Opens the row `by` rows further down, or up when `by` is negative.
    pub fn move_cursor(&mut self, by: isize, cx: &mut Context<Self>) {
        let at = match self.opened.and_then(|id| self.parts.position(id)) {
            Some(at) => at.saturating_add_signed(by),
            None => self.parts.row_at(self.sight().start),
        };
        self.open_at(at, cx);
    }

    /// Opens the row a screenful further down, or up when `down` is false.
    pub fn move_cursor_page(&mut self, down: bool, cx: &mut Context<Self>) {
        let sight = self.sight();
        let (first, last) = (self.parts.row_at(sight.start), self.parts.row_at(sight.end));
        let page = last.saturating_sub(first).max(1) as isize;
        self.move_cursor(if down { page } else { -page }, cx);
    }

    /// Opens the first row, or with `last` the last one that is known.
    pub fn move_cursor_to_end(&mut self, last: bool, cx: &mut Context<Self>) {
        self.open_at(if last { usize::MAX } else { 0 }, cx);
    }

    /// Opens the row at `at`, or the last one when there are fewer, and brings it in sight.
    fn open_at(&mut self, at: usize, cx: &mut Context<Self>) {
        let at = at.min(self.parts.len().saturating_sub(1));
        let Some(id) = self.parts.get(at).map(|row| row.id) else {
            return;
        };
        self.open(id, cx);
        let (Some(reach), sight) = (self.parts.reach(at), self.sight()) else {
            return;
        };
        // The first row brings the title over it along.
        let top = if at == 0 { 0.0 } else { reach.start };
        let start = match () {
            _ if top < sight.start => top,
            _ if reach.end > sight.end => reach.end - (sight.end - sight.start),
            _ => return,
        };
        self.scroll.set_offset(point(px(0.0), px(-start)));
        cx.notify();
    }

    /// Puts the keyboard in the search field.
    pub fn focus_search(&self, window: &mut Window, cx: &mut App) {
        let field = self.find.focus_handle(cx);
        window.focus(&field, cx);
    }

    /// From where to where the list is in sight.
    fn sight(&self) -> std::ops::Range<f32> {
        let top = -f32::from(self.scroll.offset().y);
        let height = f32::from(self.scroll.bounds().size.height);
        // Before the first drawing its height is not known.
        top..top + if height > 0.0 { height } else { 1000.0 }
    }

    /// The first row in sight and how far its top is from the top of the list, while the
    /// list is scrolled.
    fn held_row(&self) -> Option<(i64, f32)> {
        let sight = self.sight();
        if sight.start <= 0.0 {
            return None;
        }
        let at = self.parts.row_at(sight.start);
        let id = self.parts.get(at)?.id;
        Some((id, self.parts.reach(at)?.start - sight.start))
    }

    /// Scrolls so that the row that was held stands where it did.
    fn hold(&mut self, held: Option<(i64, f32)>) {
        let Some((id, from_top)) = held else { return };
        let at = self.parts.position(id);
        let Some(reach) = at.and_then(|at| self.parts.reach(at)) else {
            return;
        };
        let start = (reach.start - from_top).max(0.0);
        if start != self.sight().start {
            self.scroll.set_offset(point(px(0.0), px(-start)));
            self.motion.stand_still();
        }
    }

    /// Does `step` with the opened action, and says what was done when it can be taken back.
    fn decide(&mut self, step: ActionStep, cx: &mut Context<Self>) {
        let Some(row) = self.opened_row() else {
            return;
        };
        let (id, before) = (row.id, row.at);
        let said = match step {
            ActionStep::Cancel => Some(("Canceled".to_string(), ActionStep::PutBack)),
            ActionStep::Undo => Some(("Undone".to_string(), ActionStep::Run)),
            ActionStep::Move(at) => {
                let zone = self.zone(cx);
                let words = ActionClock::now(zone.as_deref()).after_word(at);
                Some((format!("Moved to {words}"), ActionStep::Move(before)))
            }
            ActionStep::Approve | ActionStep::Run | ActionStep::Stop | ActionStep::PutBack => None,
        };
        self.step(id, step, said, cx);
    }

    /// Takes back what a note told, and opens the action again.
    pub fn take_back(&mut self, id: i64, back: ActionStep, cx: &mut Context<Self>) {
        self.step(id, back, None, cx);
    }

    fn step(
        &mut self,
        id: i64,
        step: ActionStep,
        said: Option<(String, ActionStep)>,
        cx: &mut Context<Self>,
    ) {
        if self.deciding == Some(id) {
            return;
        }
        let store = self.store.clone();
        let asked =
            store.and_then(|store| store.update(cx, |store, cx| store.step_action(id, step, cx)));
        let Some(asked) = asked else {
            cx.emit(ScheduledEvent::Refused(NOT_DONE.to_string()));
            return;
        };
        self.deciding = Some(id);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW_AFTER).await;
            this.update(cx, |this, cx| {
                this.slow = this.deciding == Some(id);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |this, cx| {
                this.deciding = None;
                this.slow = false;
                let refusal = match result {
                    Ok(decided) if decided.done => {
                        if let Some((words, back)) = said {
                            cx.emit(ScheduledEvent::Done { id, words, back });
                        } else if matches!(step, ActionStep::PutBack | ActionStep::Run) {
                            this.open(id, cx);
                        }
                        None
                    }
                    Ok(decided) => Some(decided.refusal.unwrap_or_default()),
                    Err(_) => Some(String::new()),
                };
                if let Some(words) = refusal {
                    let said = Some(words).filter(|words| !words.trim().is_empty());
                    let words = said.unwrap_or_else(|| NOT_DONE.to_string());
                    cx.emit(ScheduledEvent::Refused(words));
                }
                this.read_again(cx);
            })
            .ok();
        })
        .detach();
    }

    fn zone(&self, cx: &App) -> Option<String> {
        let store = self.store.as_ref()?;
        store.read(cx).time_zone().map(str::to_string)
    }

    /// Opens the calendar on the time of the opened action.
    fn change_time(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, at)) = self.opened_row().map(|row| (row.id, row.at)) else {
            return;
        };
        let (zone, from) = (self.zone(cx), window.focused(cx));
        let view = cx.new(|cx| ChangeTime::new(at, zone.as_deref(), window, cx));
        let events = cx.subscribe_in(&view, window, move |this, _, event, window, cx| {
            let pressed = match event {
                ChangeTimeEvent::Saved(at) => {
                    let moved = this.opened_row().is_some_and(|row| row.at != *at);
                    if moved {
                        this.decide(ActionStep::Move(*at), cx);
                    }
                    None
                }
                ChangeTimeEvent::Left(pressed) => *pressed,
            };
            let from = this.changing.as_ref().and_then(|open| open.from.clone());
            if let Some(from) = from.filter(|_| pressed.is_none()) {
                window.focus(&from, cx);
            }
            this.close_change(pressed, cx);
        });
        self.changing = Some(Changing {
            id,
            view,
            from,
            _events: events,
        });
        cx.notify();
    }

    fn close_change(&mut self, pressed: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        self.closed_at = pressed;
        if self.changing.take().is_some() {
            cx.notify();
        }
    }
}

/// Draws the page again twice a minute, so that its words keep up with the clock: a time
/// passes on a full minute, and what is left is rounded half a minute apart from that.
fn keep_words_right(cx: &mut Context<ScheduledView>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            let wait = 30 - unix_now().rem_euclid(30);
            let wait = Duration::from_secs(wait.unsigned_abs());
            cx.background_executor().timer(wait).await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
        }
    })
}

/// Asks for at most `limit` rows of `part` after the place `after`.
fn ask(
    store: &Store,
    part: ScheduledPart,
    words: &str,
    after: Option<ScheduledPlace>,
    limit: u32,
    cx: &App,
) -> Option<Task<anyhow::Result<ScheduledRows>>> {
    let asked = ScheduledOf {
        part,
        find: words.to_string(),
        after,
        limit,
    };
    store.scheduled_rows(asked, cx)
}

/// Reads `part` from its first row on until `known` rows are there, or all of them.
async fn read_to(
    this: &gpui::WeakEntity<ScheduledView>,
    part: ScheduledPart,
    words: &str,
    known: usize,
    cx: &mut gpui::AsyncApp,
) -> Option<PartRows> {
    let mut rows = PartRows::default();
    loop {
        let after = rows.end();
        let left = known.saturating_sub(rows.rows.len());
        let limit = left.clamp(PAGE as usize, MANY) as u32;
        let asked = this.update(cx, |this, cx| {
            let store = this.store.as_ref()?;
            ask(store.read(cx), part, words, after, limit, cx)
        });
        rows.add(asked.ok()??.await.ok()?);
        if rows.is_whole() || rows.rows.len() >= known {
            return Some(rows);
        }
    }
}

/// The part a row stands in.
fn part_of(row: &ScheduledRow) -> ScheduledPart {
    match row.state {
        ScheduledState::Running => ScheduledPart::Running,
        ScheduledState::Scheduled => ScheduledPart::Scheduled,
        ScheduledState::Completed | ScheduledState::Failed => ScheduledPart::Completed,
    }
}

fn title(part: ScheduledPart) -> &'static str {
    match part {
        ScheduledPart::Running => "Running",
        ScheduledPart::Scheduled => "Scheduled",
        ScheduledPart::Completed => "Completed",
    }
}

/// The quiet line of a row: how far it is, when it will happen, or how it ended.
fn row_line(row: &ScheduledRow, clock: &ActionClock) -> String {
    match row.state {
        ScheduledState::Running => progress_words(row).unwrap_or_else(|| running_since(row, clock)),
        ScheduledState::Scheduled => clock.in_list(row.at),
        ScheduledState::Completed if row.late.is_some() => {
            format!("{}, late", clock.in_list(row.at))
        }
        ScheduledState::Completed => clock.in_list(row.at),
        ScheduledState::Failed => format!("Failed {}", clock.in_sentence(row.at)),
    }
}

impl ScheduledView {
    /// One row of the list. `ruled` says whether a line stands under it.
    fn row(
        &self,
        row: &ScheduledRow,
        ruled: bool,
        clock: &ActionClock,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.id;
        let mark = match row.state {
            ScheduledState::Running => Some(RunningRing::new(13.0).into_any_element()),
            ScheduledState::Failed => {
                Some(Mark::new(MarkKind::Fail).size(ROW_MARK).into_any_element())
            }
            ScheduledState::Scheduled | ScheduledState::Completed => None,
        };
        let bar = progress_line(row, "row-bar");
        let bar = bar.map(|bar| div().mt(px(6.0)).child(bar).into_any_element());
        let drawn = SideRow {
            id: ("scheduled-row", id.unsigned_abs()).into(),
            name: row.name.clone().into(),
            mark,
            amount: None,
            meta: row_line(row, clock).into(),
            timed: false,
            picked: self.opened == Some(id),
            ruled,
        };
        let drawn = drawn
            .draw(bar, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.open(id, cx)));
        self.motion.row(id, drawn, cx)
    }

    /// The title and the rows of one part, with the room of those that aren't drawn.
    fn part(&self, drawn: &Drawn, clock: &ActionClock, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let room = |height: f32| div().flex_none().h(px(height)).into_any_element();
        let rows = &self.parts.part(drawn.part).rows;
        let heading = group_title(title(drawn.part), cx);
        let mut children = vec![
            self.motion
                .title(drawn.part, drawn.part as u64, heading, cx),
            room(drawn.before),
        ];
        for at in drawn.rows.clone() {
            let picked = |at: usize| rows.get(at).is_some_and(|row| self.opened == Some(row.id));
            let ruled = at + 1 < rows.len() && !picked(at) && !picked(at + 1);
            children.push(self.row(&rows[at], ruled, clock, cx));
        }
        children.push(room(drawn.after));
        children
    }

    fn side(&mut self, clock: &ActionClock, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let fresh = first_draw("scheduled-shown", window);
        let sight = self.sight();
        if sight.end + AHEAD > self.parts.height() {
            self.read_on(cx);
        }
        let in_sight = self.parts.row_at(sight.start)..=self.parts.row_at(sight.end);
        let rows: Vec<_> = self
            .parts
            .rows()
            .map(|(part, row)| (row.id, part))
            .collect();
        self.motion.take(&rows, self.opened, in_sight, fresh, cx);
        let drawn = self.parts.drawn(sight.start - NEAR..sight.end + NEAR);
        let children: Vec<AnyElement> = drawn
            .iter()
            .flat_map(|part| self.part(part, clock, cx))
            .collect();
        let nothing = children.is_empty().then(|| {
            div()
                .p(px(26.0))
                .text_body()
                .text_color(colors.soft)
                .child("Nothing found.")
        });
        let list = div()
            .id("scheduled-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(8.0))
            .pb(px(8.0))
            .children(nothing)
            .children(children);
        let find = div().flex_none().mt(px(12.0)).mr(px(12.0)).ml(px(18.0));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(side_width(self.room.width(window))))
            .min_h_0()
            .border_r_1()
            .border_color(colors.line)
            .child(find.child(self.find.clone()))
            .child(self.motion.frame(self.scroll.offset(), list))
    }

    /// The button for the opened action as it stands, with the calendar under it while the
    /// time is changed.
    fn button(&self, row: &ScheduledRow, cx: &mut Context<Self>) -> Option<Div> {
        let action = self
            .action
            .as_ref()
            .filter(|action| action.row.id == row.id);
        let button = |id: &'static str, label: &'static str| {
            Button::new((id, row.id.unsigned_abs()), label)
                .plain()
                .working(self.slow && self.deciding == Some(row.id))
                .by_keyboard(&self.button_focus)
        };
        let step = |id, label, step: ActionStep| {
            button(id, label).on_click(cx.listener(move |this, _, _, cx| this.decide(step, cx)))
        };
        let button = match row.state {
            ScheduledState::Scheduled => {
                let change = button("scheduled-time", "Change time");
                change.on_click(cx.listener(|this, click, window, cx| {
                    let same = this.closed_at.take();
                    if same.is_none() || pressed_at(click) != same {
                        this.change_time(window, cx);
                    }
                }))
            }
            ScheduledState::Running => step("scheduled-stop", "Stop", ActionStep::Stop),
            ScheduledState::Completed if action?.undo => {
                step("scheduled-undo", "Undo", ActionStep::Undo)
            }
            ScheduledState::Failed if action?.again => {
                step("scheduled-again", "Try again", ActionStep::Run)
            }
            ScheduledState::Completed | ScheduledState::Failed => return None,
        };
        let changing = self.changing.as_ref();
        let changing = changing.filter(|open| open.id == row.id);
        let popup = changing.map(|open| popup_under(28.0, open.view.clone()));
        Some(div().relative().child(button).children(popup))
    }

    /// The opened action.
    fn pane(
        &mut self,
        row: &ScheduledRow,
        clock: &ActionClock,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // A button that takes the place of another one fades in, as on Today.
        let before = self.shown.replace((row.id, row.state));
        let still = before.is_none_or(|(id, _)| id != row.id);
        if before != self.shown {
            self.button_turn = self.button_turn.wrapping_add(1);
        }
        let colors = cx.theme().colors;
        let action = self
            .action
            .as_ref()
            .filter(|action| action.row.id == row.id);
        let name = div()
            .flex_1()
            .min_w_0()
            .text_title()
            .text_color(colors.ink)
            .child(row.name.clone());
        let menu = (row.state == ScheduledState::Scheduled).then(|| self.menu.clone());
        let head = div()
            .flex()
            .items_start()
            .gap(px(12.0))
            .child(name)
            .children(menu);
        let why = action.and_then(|action| action.why.as_deref());
        let button = self.button(row, cx);
        let has_room = button.is_some() || action.is_none();
        let button = div().flex().gap(px(6.0)).children(button);
        let button = div()
            .mb(px(18.0))
            .when(has_room, |this| this.mt(px(14.0)))
            .when(action.is_none(), |this| this.min_h(px(28.0)))
            .child(Appear::new(("scheduled-button", self.button_turn), button).skip(still));
        div()
            .id(("scheduled-pane", row.id.unsigned_abs()))
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .pt(px(20.0))
            .px(px(26.0))
            .pb(px(26.0))
            .child(head)
            .child(how_it_stands(row, why, clock, cx))
            .child(button)
            .children(action.map(|action| what_it_does(action, clock, cx)))
            .into_any_element()
    }
}

impl Render for ScheduledView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.stale && self.reading.is_none() {
            self.read(cx);
        }
        let page = div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .size_full()
            .child(self.room.probe(cx.entity().downgrade()));
        let Some(found) = &self.found else {
            return page;
        };
        if found.is_empty() && self.parts.is_empty() && self.words(cx).is_empty() {
            return page.child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .px(px(40.0))
                    .text_center()
                    .text_body()
                    .text_color(cx.theme().colors.soft)
                    .child(
                        "Nothing is scheduled. Ask for something below and say when it should \
                         happen.",
                    ),
            );
        }
        let zone = self.zone(cx);
        let clock = ActionClock::now(zone.as_deref());
        let side = self.side(&clock, window, cx);
        let row = self.opened_row().cloned();
        let waits = |row: &ScheduledRow| row.state == ScheduledState::Scheduled;
        if !row.as_ref().is_none_or(waits) {
            // Its time can't be changed any more. The keyboard is not for the button then:
            // the Enter that was meant for the time would press it.
            self.changing = None;
            if self.menu.focus_handle(cx).is_focused(window) {
                // The menu went, and the button that stands there now has the keyboard.
                let button = self.button_focus.clone();
                window.defer(cx, move |window, cx| button.focus(window, cx));
            }
        }
        page.child(side)
            .children(row.map(|row| self.pane(&row, &clock, cx)))
    }
}
