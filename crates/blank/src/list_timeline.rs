//! A list's timeline: its rows as bars under the heading of days.

use blank_core::{Json, JsonMap, Origin, TimelinePage};
use blank_ui::ToastTone;
use gpui::{
    AnyElement, App, Context, Entity, Focusable, Pixels, Point, StyleRefinement, Subscription,
    Window, div, prelude::*, px,
};

use crate::days::{day_from_days, day_text, days_from_civil, parse_day};
use crate::timeline_view::{TimelineBar, TimelineEvent, TimelineMore, TimelineView};

use super::{ListEvent, ListView, PAGE_EDGE, ROW_EDGE};

/// How many rows a timeline read gives at most, and how many a click reads more.
const TIMELINE_ROWS: u64 = 500;

/// The timeline view showing a list's timeline, and the subscription to what it tells
/// the list.
struct TimelineEntry {
    view: Entity<TimelineView>,
    _events: Subscription,
}

/// What a list keeps for its timeline.
#[derive(Default)]
pub(super) struct TimelineState {
    /// The rows read for the current stretch, with all pages loaded so far.
    pub(super) page: Option<TimelinePage>,
    /// The timeline view, once it has been drawn.
    view: Option<TimelineEntry>,
    /// Why the timeline's rows could not be read, when they could not.
    pub(super) problem: Option<String>,
    /// Counts reads so late answers for older reads are ignored.
    reads: u64,
    /// The stretch of days the rows were last asked for.
    stretch: Option<(String, String)>,
    /// The days the timeline last said it shows.
    shown: Option<(String, String)>,
    /// Whether the view has been given its first bars.
    placed: bool,
    /// Whether the next rows of the stretch are being read.
    more_loading: bool,
    /// Whether a read for a stretch is on its way.
    reading: bool,
}

impl TimelineState {
    /// Forgets the timeline shown while another list is opened.
    pub(super) fn clear(&mut self) {
        self.page = None;
        self.view = None;
        self.problem = None;
        self.reads = self.reads.wrapping_add(1);
        self.stretch = None;
        self.shown = None;
        self.placed = false;
        self.more_loading = false;
        self.reading = false;
    }
}

/// A day written `YYYY-MM-DD` as a day number.
fn day_number(text: &str) -> Option<i64> {
    parse_day(text).map(days_from_civil)
}

/// The stretch read around the days in view: as many days again on each side.
fn stretch_around(first_day: &str, last_day: &str) -> Option<(String, String)> {
    let first = day_number(first_day)?;
    let last = day_number(last_day)?;
    let days = last - first + 1;
    if days <= 0 {
        return None;
    }
    Some((
        day_text(day_from_days(first - days)),
        day_text(day_from_days(last + days)),
    ))
}

/// The value written to a column for a new day, keeping its time of day when it has one.
fn day_value(day: &str, column: &blank_core::SpanColumn, time: Option<&str>) -> String {
    if column.time {
        match time.filter(|time| !time.is_empty()) {
            Some(time) => format!("{day} {time}"),
            None => day.to_string(),
        }
    } else {
        day.to_string()
    }
}

/// A timeline's rows as the timeline view draws them.
fn timeline_bars(page: &TimelinePage) -> Vec<TimelineBar> {
    page.rows
        .iter()
        .map(|row| TimelineBar {
            row: row.row_key.clone(),
            id: row.id.clone(),
            name: row.name.clone(),
            detail: row.detail.clone(),
            start: row.start.clone(),
            end: row.end.clone(),
            after: row.after.clone(),
            opens: row.opens.clone(),
        })
        .collect()
}

/// How a timeline takes the room its parent gives it.
fn timeline_style() -> StyleRefinement {
    StyleRefinement::default()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
}

impl ListView {
    /// The timeline rows that were read last, when the list declares a timeline.
    pub fn timeline_page(&self) -> Option<&TimelinePage> {
        self.views.timeline.page.as_ref()
    }

    /// The first and last days, as `YYYY-MM-DD`, of the days the timeline shows.
    pub fn timeline_span(&self, cx: &App) -> Option<(String, String)> {
        self.views
            .timeline
            .view
            .as_ref()
            .and_then(|entry| entry.view.read(cx).shown_span())
    }

    /// The timeline view entity, once it has been drawn.
    pub fn timeline_view(&self) -> Option<Entity<TimelineView>> {
        self.views
            .timeline
            .view
            .as_ref()
            .map(|entry| entry.view.clone())
    }

    /// Opens the timeline with the first day of `month`, written `YYYY-MM`, at the left,
    /// for a picture.
    pub fn show_timeline_month_for_picture(&mut self, month: &str, cx: &mut Context<Self>) {
        let Some((year, month)) = crate::days::parse_month(month) else {
            return;
        };
        let first = format!("{year:04}-{month:02}-01");
        let view = self.ensure_timeline_view(cx);
        view.update(cx, |view, cx| view.open_at_day(&first, cx));
        cx.notify();
    }

    /// Shows the timeline at `scale`, `days`, `weeks` or `months`, for a picture.
    pub fn show_timeline_scale_for_picture(&mut self, scale: &str, cx: &mut Context<Self>) {
        let view = self.ensure_timeline_view(cx);
        let scale = scale.to_string();
        view.update(cx, |view, cx| view.show_scale(&scale, cx));
        cx.notify();
    }

    /// Scrolls the timeline's rows down to a row, for a picture.
    pub fn scroll_timeline_rows_for_scene(&mut self, row: usize, cx: &mut Context<Self>) {
        let view = self.ensure_timeline_view(cx);
        view.update(cx, |view, cx| view.scroll_rows_for_scene(row, cx));
        cx.notify();
    }

    /// Where to press and let go to move a timeline bar or stretch its end, for the
    /// walk-through.
    pub fn timeline_drag_points_for_scene(
        &self,
        row: usize,
        shift_days: i32,
        stretch_end: bool,
        cx: &App,
    ) -> Option<(Point<Pixels>, Point<Pixels>)> {
        self.views
            .timeline
            .view
            .as_ref()?
            .view
            .read(cx)
            .drag_points_for_scene(row, shift_days, stretch_end)
    }

    /// Where to press and let go to draw a link from one bar to another, for the
    /// walk-through.
    pub fn timeline_link_points_for_scene(
        &self,
        from: usize,
        to: usize,
        cx: &App,
    ) -> Option<(Point<Pixels>, Point<Pixels>)> {
        self.views
            .timeline
            .view
            .as_ref()?
            .view
            .read(cx)
            .link_points_for_scene(from, to)
    }

    /// Whether one bar may take a link from another, for the walk-through.
    pub fn timeline_can_link_for_scene(&self, from: usize, to: usize, cx: &App) -> bool {
        self.views
            .timeline
            .view
            .as_ref()
            .is_some_and(|entry| entry.view.read(cx).can_link_for_scene(from, to))
    }

    /// Where to click an arrow's line to mark it, for the walk-through.
    pub fn timeline_arrow_click_for_scene(
        &self,
        later: usize,
        earlier_id: &str,
        cx: &App,
    ) -> Option<Point<Pixels>> {
        self.views
            .timeline
            .view
            .as_ref()?
            .view
            .read(cx)
            .arrow_click_point_for_scene(later, earlier_id)
    }

    /// Whether the list's page declares a timeline.
    pub fn has_timeline(&self) -> bool {
        self.page
            .as_ref()
            .is_some_and(|page| page.views.timeline.is_some())
    }

    /// Shows the timeline rows read for this list.
    pub fn show_timeline(&mut self, page: TimelinePage, cx: &mut Context<Self>) {
        self.views.timeline.page = Some(page);
        self.views.timeline.problem = None;
        if self.views.timeline.view.is_some() {
            self.apply_timeline_to_view(cx);
        }
        cx.notify();
    }

    /// Says why the timeline's rows could not be read, without dropping the list's rows.
    pub fn fail_timeline(&mut self, reason: impl Into<String>, cx: &mut Context<Self>) {
        self.views.timeline.problem = Some(reason.into());
        self.views.timeline.page = None;
        self.views.timeline.stretch = None;
        self.views.timeline.more_loading = false;
        self.views.timeline.reading = false;
        if let Some(entry) = self.views.timeline.view.as_ref() {
            let view = entry.view.clone();
            view.update(cx, |view, cx| {
                view.set_bars(&[], cx);
                view.set_move_enabled(false, cx);
                view.set_start_stretch_enabled(false, cx);
                view.set_end_stretch_enabled(false, cx);
                view.set_link_enabled(false, cx);
                view.set_more(None, cx);
            });
        }
        cx.notify();
    }

    /// The timeline view, made the first time the timeline is drawn.
    fn ensure_timeline_view(&mut self, cx: &mut Context<Self>) -> Entity<TimelineView> {
        if let Some(entry) = self.views.timeline.view.as_ref() {
            return entry.view.clone();
        }
        let heading = self.timeline_name_heading();
        let today = self.calendar_today(cx).unwrap_or_default();
        let view = cx.new(|cx| TimelineView::new(&today, &heading, cx));
        let events = cx.subscribe(
            &view,
            |this: &mut ListView, _, event: &TimelineEvent, cx| {
                this.timeline_event(event, cx);
            },
        );
        self.views.timeline.view = Some(TimelineEntry {
            view: view.clone(),
            _events: events,
        });
        if self.views.timeline.page.is_some() {
            self.apply_timeline_to_view(cx);
        }
        view
    }

    /// Whether dragging and stretching bars is on, from the answer and the list's
    /// timeline.
    fn timeline_move_settings(&self, page: &TimelinePage) -> (bool, bool, bool) {
        let end_declared = self
            .page
            .as_ref()
            .and_then(|page| page.views.timeline.as_ref())
            .is_some_and(|timeline| timeline.end.is_some());
        match page.move_span.as_ref() {
            None => (false, false, false),
            Some(span) => (
                span.start.is_some() && (!end_declared || span.end.is_some()),
                span.start.is_some() && end_declared,
                span.end.is_some(),
            ),
        }
    }

    /// Gives the timeline view the rows and settings of the page read last.
    fn apply_timeline_to_view(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self
            .views
            .timeline
            .view
            .as_ref()
            .map(|entry| entry.view.clone())
        else {
            return;
        };
        let Some(page) = self.views.timeline.page.clone() else {
            return;
        };
        let bars = timeline_bars(&page);
        let (moving, start_stretch, end_stretch) = self.timeline_move_settings(&page);
        let linking = page.link.is_some();
        let placed = self.views.timeline.placed;
        view.update(cx, |view, cx| {
            if placed {
                view.set_bars(&bars, cx);
            } else {
                view.show(&bars, cx);
            }
            view.set_move_enabled(moving, cx);
            view.set_start_stretch_enabled(start_stretch, cx);
            view.set_end_stretch_enabled(end_stretch, cx);
            view.set_link_enabled(linking, cx);
        });
        self.views.timeline.placed = true;
        self.refresh_timeline_more(cx);
    }

    /// Updates the quiet button and count under the timeline's last row.
    fn refresh_timeline_more(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self
            .views
            .timeline
            .view
            .as_ref()
            .map(|entry| entry.view.clone())
        else {
            return;
        };
        let more = self.views.timeline.page.as_ref().and_then(|page| {
            let total = page.total?;
            let shown = page.rows.len() as u64;
            let remaining = total.saturating_sub(shown);
            if remaining == 0 {
                return None;
            }
            let step = remaining.min(TIMELINE_ROWS);
            Some(TimelineMore {
                label: format!("Show {} more", super::list_views::grouped(step)),
                count: format!(
                    "{} of {}",
                    super::list_views::grouped(shown),
                    super::list_views::grouped(total)
                ),
                dimmed: self.views.timeline.more_loading || self.views.timeline.reading,
            })
        });
        view.update(cx, |view, cx| view.set_more(more, cx));
    }

    /// The name of the column the timeline takes its names from.
    fn timeline_name_heading(&self) -> String {
        let Some(page) = self.page.as_ref() else {
            return String::new();
        };
        let Some(timeline) = page.views.timeline.as_ref() else {
            return String::new();
        };
        match timeline.name.as_deref() {
            Some(name) => page
                .columns
                .iter()
                .find(|column| column.name == name)
                .map_or_else(|| name.to_string(), |column| column.name.clone()),
            None => page
                .columns
                .first()
                .map(|column| column.name.clone())
                .unwrap_or_default(),
        }
    }

    /// Reads the list's timeline rows around the days in view, when it declares one.
    pub(super) fn reload_timeline(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.page.as_ref() else {
            return;
        };
        if page.views.timeline.is_none() {
            return;
        }
        if let Some(entry) = self.views.timeline.view.as_ref()
            && let Some(span) = entry.view.read(cx).shown_span()
        {
            self.views.timeline.shown = Some(span);
        }
        let Some((first_day, last_day)) = self.views.timeline.shown.clone() else {
            return;
        };
        let Some((first, last)) = stretch_around(&first_day, &last_day) else {
            return;
        };
        self.read_timeline_stretch(first, last, cx);
    }

    /// Reads a stretch of days, starting again at the first rows.
    fn read_timeline_stretch(&mut self, first: String, last: String, cx: &mut Context<Self>) {
        let Some(page) = self.page.as_ref() else {
            return;
        };
        if page.views.timeline.is_none() {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        let Some(list) = self.list_id.clone() else {
            return;
        };
        let query = self.current_choices().query();
        let scope = self.scope.clone();
        self.views.timeline.reads = self.views.timeline.reads.wrapping_add(1);
        let attempt = self.views.timeline.reads;
        self.views.timeline.stretch = Some((first.clone(), last.clone()));
        self.views.timeline.more_loading = false;
        self.views.timeline.reading = true;
        self.refresh_timeline_more(cx);
        let asked = store.read(cx).timeline(
            &list,
            scope.as_deref(),
            query.search.as_deref(),
            query.filters,
            Some(&first),
            Some(&last),
            0,
            cx,
        );
        let Some(asked) = asked else {
            self.views.timeline.reading = false;
            return;
        };
        cx.spawn(async move |this, cx| {
            let answer = asked.await;
            this.update(cx, |this, cx| {
                if this.list_id.as_deref() != Some(list.as_str())
                    || this.views.timeline.reads != attempt
                {
                    return;
                }
                this.views.timeline.reading = false;
                match answer {
                    Ok(page) => this.timeline_answer(page, first, last, cx),
                    Err(error) => this.fail_timeline(format!("{error:#}"), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Takes a stretch's rows, keeping the days and scale shown where they are.
    fn timeline_answer(
        &mut self,
        page: TimelinePage,
        first: String,
        last: String,
        cx: &mut Context<Self>,
    ) {
        self.views.timeline.page = Some(page);
        self.views.timeline.stretch = Some((first, last));
        self.views.timeline.problem = None;
        self.views.timeline.more_loading = false;
        self.apply_timeline_to_view(cx);
        self.timeline_check_stretch(cx);
        cx.notify();
    }

    /// Reads a new stretch when the view comes within a third of a screen of what was
    /// read.
    fn timeline_check_stretch(&mut self, cx: &mut Context<Self>) {
        if self.views.timeline.reading {
            return;
        }
        let Some(page) = self.page.as_ref() else {
            return;
        };
        if page.views.timeline.is_none() {
            return;
        }
        let Some((shown_first, shown_last)) = self.views.timeline.shown.clone() else {
            return;
        };
        let Some((first, last)) = stretch_around(&shown_first, &shown_last) else {
            return;
        };
        let Some((read_first, read_last)) = self.views.timeline.stretch.clone() else {
            self.read_timeline_stretch(first, last, cx);
            return;
        };
        let (Some(sf), Some(sl), Some(rf), Some(rl)) = (
            day_number(&shown_first),
            day_number(&shown_last),
            day_number(&read_first),
            day_number(&read_last),
        ) else {
            return;
        };
        let shown_days = sl - sf + 1;
        if shown_days <= 0 {
            return;
        }
        let third = shown_days as f64 / 3.0;
        let near = (sf - rf) as f64 <= third || (rl - sl) as f64 <= third;
        if near && self.views.timeline.stretch.as_ref() != Some(&(first.clone(), last.clone())) {
            self.read_timeline_stretch(first, last, cx);
        }
    }

    /// Takes what the timeline tells the list.
    fn timeline_event(&mut self, event: &TimelineEvent, cx: &mut Context<Self>) {
        match event {
            TimelineEvent::Opened(at) => cx.emit(ListEvent::Opened(at.clone())),
            TimelineEvent::Moved { row, start, end } => {
                self.timeline_moved(row, start, end, cx);
            }
            TimelineEvent::Shown {
                first_day,
                last_day,
            } => {
                self.views.timeline.shown = Some((first_day.clone(), last_day.clone()));
                self.timeline_check_stretch(cx);
            }
            TimelineEvent::ShowMore => self.timeline_more(cx),
            TimelineEvent::Linked { row, after } => self.timeline_linked(row, after, cx),
            TimelineEvent::Unlinked { row, after } => self.timeline_unlinked(row, after, cx),
        }
    }

    /// Reads the next rows of the stretch shown and adds them under the ones shown.
    fn timeline_more(&mut self, cx: &mut Context<Self>) {
        if self.views.timeline.more_loading || self.views.timeline.reading {
            return;
        }
        let Some(page) = self.views.timeline.page.as_ref() else {
            return;
        };
        let Some(total) = page.total else {
            return;
        };
        let shown = page.rows.len() as u64;
        if total <= shown {
            return;
        }
        let Some((first, last)) = self.views.timeline.stretch.clone() else {
            return;
        };
        let Some(store) = self.store.clone() else {
            return;
        };
        let Some(list) = self.list_id.clone() else {
            return;
        };
        let query = self.current_choices().query();
        let scope = self.scope.clone();
        let attempt = self.views.timeline.reads;
        let offset = u32::try_from(shown).unwrap_or(u32::MAX);
        let asked = store.read(cx).timeline(
            &list,
            scope.as_deref(),
            query.search.as_deref(),
            query.filters,
            Some(&first),
            Some(&last),
            offset,
            cx,
        );
        let Some(asked) = asked else {
            return;
        };
        self.views.timeline.more_loading = true;
        self.refresh_timeline_more(cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = asked.await;
            this.update(cx, |this, cx| {
                if this.list_id.as_deref() != Some(list.as_str())
                    || this.views.timeline.reads != attempt
                    || this.views.timeline.stretch.as_ref() != Some(&(first.clone(), last.clone()))
                {
                    return;
                }
                this.views.timeline.more_loading = false;
                match answer {
                    Ok(incoming) => {
                        let total = incoming.total;
                        let rows = incoming.rows;
                        let Some(page) = this.views.timeline.page.as_mut() else {
                            this.refresh_timeline_more(cx);
                            return;
                        };
                        page.rows.extend(rows);
                        if let Some(total) = total {
                            page.total = Some(total);
                        }
                        this.apply_timeline_to_view(cx);
                        cx.notify();
                    }
                    Err(_) => {
                        this.refresh_timeline_more(cx);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Sends the change for a bar let go at new days.
    fn timeline_moved(&mut self, row: &Json, start: &str, end: &str, cx: &mut Context<Self>) {
        let Some(page) = self.views.timeline.page.clone() else {
            return;
        };
        let Some(span) = page.move_span.clone() else {
            return;
        };
        let Some(row_data) = page
            .rows
            .iter()
            .find(|row_data| row_data.row_key.as_ref() == Some(row))
        else {
            return;
        };
        let Some(original_start) = row_data
            .start
            .as_deref()
            .and_then(parse_day)
            .map(days_from_civil)
        else {
            return;
        };
        let original_end = row_data
            .end
            .as_deref()
            .and_then(parse_day)
            .map(days_from_civil)
            .filter(|end| *end >= original_start)
            .unwrap_or(original_start);
        let Some(new_start) = parse_day(start).map(days_from_civil) else {
            return;
        };
        let Some(new_end) = parse_day(end).map(days_from_civil) else {
            return;
        };
        let start_changed = new_start != original_start;
        let end_changed = new_end != original_end;
        let mut set = JsonMap::new();
        if start_changed && let Some(column) = span.start.as_ref() {
            set.insert(
                column.column.clone(),
                Json::String(day_value(start, column, row_data.start_time.as_deref())),
            );
        }
        if end_changed && let Some(column) = span.end.as_ref() {
            let keep_empty = row_data.end.is_none() && start_changed;
            if !keep_empty {
                set.insert(
                    column.column.clone(),
                    Json::String(day_value(end, column, row_data.end_time.as_deref())),
                );
            }
        }
        if set.is_empty() {
            return;
        }
        let mut change = JsonMap::new();
        change.insert("op".to_string(), Json::String("update".to_string()));
        change.insert("table".to_string(), Json::String(span.table.clone()));
        change.insert("key".to_string(), row.clone());
        change.insert("set".to_string(), Json::Object(set));
        self.send_timeline_change(Json::Object(change), cx);
    }

    /// Sends the change that makes a row come after the bar whose id is `after`.
    fn timeline_linked(&mut self, row: &Json, after: &str, cx: &mut Context<Self>) {
        let Some(page) = self.views.timeline.page.clone() else {
            return;
        };
        let Some(link) = page.link.clone() else {
            return;
        };
        let mut set = JsonMap::new();
        set.insert(link.column.clone(), Json::String(after.to_string()));
        let mut change = JsonMap::new();
        change.insert("op".to_string(), Json::String("update".to_string()));
        change.insert("table".to_string(), Json::String(link.table));
        change.insert("key".to_string(), row.clone());
        change.insert("set".to_string(), Json::Object(set));
        self.send_timeline_change(Json::Object(change), cx);
    }

    /// Sends the change that takes a row out from after the arrow marked on it.
    fn timeline_unlinked(&mut self, row: &Json, _after: &str, cx: &mut Context<Self>) {
        let Some(page) = self.views.timeline.page.clone() else {
            return;
        };
        let Some(link) = page.link.clone() else {
            return;
        };
        let mut set = JsonMap::new();
        set.insert(link.column.clone(), Json::Null);
        let mut change = JsonMap::new();
        change.insert("op".to_string(), Json::String("update".to_string()));
        change.insert("table".to_string(), Json::String(link.table));
        change.insert("key".to_string(), row.clone());
        change.insert("set".to_string(), Json::Object(set));
        self.send_timeline_change(Json::Object(change), cx);
    }

    /// Sends one hand change from the timeline and takes how it went.
    fn send_timeline_change(&mut self, change: Json, cx: &mut Context<Self>) {
        let origin = Origin::List {
            list: self.list_id.clone().unwrap_or_default(),
        };
        let Some(asked) = self
            .store
            .as_ref()
            .and_then(|store| store.read(cx).change(origin, vec![change], cx))
        else {
            self.apply_timeline_to_view(cx);
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |this, cx| match result {
                Ok(changed) if changed.done => {
                    tracing::info!(rows = 1, "a list change was done");
                    this.tell("Saved.", ToastTone::Good, changed.change, cx);
                }
                Ok(changed) => {
                    tracing::info!("a list change was refused");
                    let words = changed.refusal.unwrap_or_else(|| {
                        "This could not be saved, and nothing was changed.".to_string()
                    });
                    this.tell(words, ToastTone::Bad, None, cx);
                    this.apply_timeline_to_view(cx);
                    cx.notify();
                }
                Err(_) => {
                    tracing::warn!("a list change did not go through");
                    this.tell(
                        "Blank could not save this. Nothing was changed.",
                        ToastTone::Bad,
                        None,
                        cx,
                    );
                    this.apply_timeline_to_view(cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The timeline in place of the rows and the column names.
    pub(super) fn render_timeline_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(problem) = self.views.timeline.problem.clone() {
            return super::list_views::read_failure(problem, cx);
        }
        let can_add = self
            .page
            .as_ref()
            .and_then(|page| page.edit.as_ref())
            .is_some_and(|edit| edit.can_add);
        let mut body = div().flex().flex_col().flex_1().min_h_0();
        if let Some(form) = self.form.clone() {
            body = body.child(
                div()
                    .flex_none()
                    .mx(px(PAGE_EDGE - 6.0))
                    .mt(px(8.0))
                    .mb(px(7.0))
                    .child(form),
            );
        }
        let view = self.ensure_timeline_view(cx);
        body = body.child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .px(px(ROW_EDGE))
                .pb(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .child(view.cached(timeline_style())),
                ),
        );
        if can_add && self.form.is_none() {
            body = body.child(self.board_new_row(cx));
        }
        body.into_any_element()
    }
    /// Puts the keyboard on the timeline, when the list shows its timeline.
    pub(super) fn focus_timeline_first(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.shows_timeline() {
            return false;
        }
        if let Some(entry) = self.views.timeline.view.as_ref() {
            let handle = entry.view.read(cx).focus_handle(cx);
            handle.focus(window, cx);
            cx.notify();
        }
        true
    }
}
