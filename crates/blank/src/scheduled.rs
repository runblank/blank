//! The page of the actions that run at a time of their own: what runs, what waits for its
//! time and what is done, with one of them opened beside them.

pub mod change_time;
pub mod opened;
pub mod parts;

use blank_protocol::{
    ScheduledOf, ScheduledPart, ScheduledPlace, ScheduledRow, ScheduledRows, ScheduledState,
};
use blank_theme::ActiveTheme;
use blank_ui::{Mark, MarkKind, RunningRing, TextStyles};
use gpui::{
    AnyElement, App, Context, Div, Entity, Focusable, IntoElement, Render, ScrollHandle,
    Subscription, Task, Window, div, point, prelude::*, px,
};

use crate::{
    action_time::ActionClock,
    room::Room,
    side_list::{ListMotion, ROW_MARK, SideRow, first_draw, group_title, side_width},
    store::{Store, StoreEvent},
    whatsapp::parts::{FindEvent, FindField},
};
use opened::{progress_line, progress_words, running_since};
use parts::{Drawn, PAGE, PARTS, PartRows, Parts};

/// How far above and below what is in sight rows are drawn too.
const NEAR: f32 = 300.0;
/// How many rows are read at once at most when many are read again.
const MANY: usize = 500;
/// How near the end of the rows the next page is read.
const AHEAD: f32 = 1000.0;

/// The page of the actions that run at a time of their own.
pub struct ScheduledView {
    store: Option<Entity<Store>>,
    _news: Option<Subscription>,
    find: Entity<FindField>,
    _find: Subscription,
    /// The rows, once they were read, with the words they were searched with.
    parts: Parts,
    found: Option<String>,
    /// Whether something changed since the rows were read.
    stale: bool,
    reading: Option<Task<()>>,
    more: Option<Task<()>>,
    /// The action that is opened.
    opened: Option<i64>,
    scroll: ScrollHandle,
    motion: ListMotion<ScheduledPart>,
    room: Room,
}

impl ScheduledView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| FindField::new("Search", window, cx).without_cross());
        let find_events = cx.subscribe(&find, |this, _, event, cx| match event {
            FindEvent::Changed => this.read_again(cx),
            FindEvent::Key(_) => {}
        });
        Self {
            store: None,
            _news: None,
            find,
            _find: find_events,
            parts: Parts::default(),
            found: None,
            stale: true,
            reading: None,
            more: None,
            opened: None,
            scroll: ScrollHandle::new(),
            motion: ListMotion::default(),
            room: Room::new(),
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

    /// Reads the first rows of every part. Further rows that are known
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
        self.stale = false;
        self.reading = Some(cx.spawn(async move |this, cx| {
            let firsts = (running.await, scheduled.await, completed.await);
            if let (Ok(running), Ok(scheduled), Ok(completed)) = firsts {
                let firsts = [running, scheduled, completed];
                let again = this.update(cx, |this, cx| this.take_firsts(&words, firsts, cx));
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

    fn zone(&self, cx: &App) -> Option<String> {
        let store = self.store.as_ref()?;
        store.read(cx).time_zone().map(str::to_string)
    }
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
            ScheduledState::Running => Some(RunningRing.into_any_element()),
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
            picked: self.opened == Some(id),
            ruled,
        };
        let drawn = drawn
            .draw(bar, cx)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.opened = Some(id);
                cx.notify();
            }));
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
        page.child(side)
    }
}
