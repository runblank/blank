use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use blank_core::{ItemState, PersonsStep, Proof, SheetRef, TodayEmail, TodayItem, keep_places};
use blank_theme::ActiveTheme;
use blank_ui::motion::{Appear, GlideSpace, LIT, Leave, Lit, QUICK, Side, Tint};
use blank_ui::sizes::CORNER_CONTROL;
use blank_ui::{Button, Mark, MarkKind, RowMenu, RowMenuEvent, RowMenuItem, TextStyles, icons};
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, Focusable, FontWeight, IntoElement,
    Render, ScrollHandle, Subscription, Task, Window, div, prelude::*, px,
};

use crate::cloud_time::{clock_text, local_time};
use crate::mail_beside::changes_of;
use crate::mail_thread_format::time_text;
use crate::quote::quoted;
use crate::room::Room;
use crate::whatsapp::step_button;

/// Which group on Today's list a row belongs to, in the order the groups show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Group {
    Waiting,
    Failed,
    Held,
    Done,
}

const GROUPS: [Group; 4] = [Group::Waiting, Group::Failed, Group::Held, Group::Done];

impl Group {
    fn of(state: ItemState) -> Self {
        match state {
            ItemState::Waiting | ItemState::NeedsLook => Group::Waiting,
            ItemState::Failed => Group::Failed,
            ItemState::Held => Group::Held,
            ItemState::Approved => Group::Done,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Group::Waiting => "Waiting for you",
            Group::Failed => "Could not be done",
            Group::Held => "On hold",
            Group::Done => "Done today",
        }
    }

    /// The stable number used in element ids for this group.
    fn key(self) -> usize {
        match self {
            Group::Waiting => 0,
            Group::Failed => 1,
            Group::Held => 2,
            Group::Done => 3,
        }
    }
}

/// The rows of Today.
pub struct Today {
    items: Vec<TodayItem>,
    /// Where the rows are scrolled to. Held here so the place is kept while another view
    /// is on screen.
    scroll: ScrollHandle,
    /// The row the keyboard is on, by its id.
    cursor: Option<i64>,
    /// The menu of the picked row.
    menu: Option<RowMenuEntry>,
    /// Whether the next render should open the menu, for pictures.
    open_menu_scene: bool,
    /// The words that follow the time in the rows with an email, as last shown.
    clock_key: Option<String>,
    /// The timer that checks whether those words have changed.
    _clock: Option<Task<()>>,
    /// Where rows and group titles glide inside the list.
    space: GlideSpace,
    /// The row picked on the last drawing, to tell a pick change from a list change.
    shown_pick: Option<i64>,
    /// The rows and groups the last drawing showed, to tell what changed.
    shown_rows: HashMap<i64, Group>,
    shown_groups: HashSet<Group>,
    /// Rows that have been shown at least once, to tell new rows from returning ones.
    known_rows: HashSet<i64>,
    /// Rows whose new-row colour and fade-in are still running.
    lit_at: HashMap<i64, Instant>,
    fade_at: HashMap<i64, Instant>,
    /// The plan words and row last drawn, to fade changed words in place.
    shown_plan: Option<(i64, String)>,
    plan_gen: u64,
    /// The plan colour moving between states.
    plan_tint: Option<Tint>,
    /// The action shown last for the picked row, to fade buttons when it changes.
    shown_action: Option<(i64, Option<ActionKind>)>,
    action_gen: u64,
    action_leave: Leave<ActionOld>,
    /// The room Today itself has on screen.
    room: Room,
}

/// The buttons in Today's action row for the picked row.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ActionKind {
    Approve {
        label: String,
        email: bool,
    },
    /// Opens what only a person can do.
    Step(&'static str),
    Undo,
}

/// An action row that is fading out after being replaced.
#[derive(Clone)]
struct ActionOld {
    id: i64,
    kind: ActionKind,
}

/// Draws an action row without handlers, for the old buttons to fade out.
fn old_action_view(old: &ActionOld) -> Div {
    let mut row = div().flex().items_center().gap(px(4.0));
    match &old.kind {
        ActionKind::Undo => {
            row = row.child(Button::new(("today-old-undo", old.id as u64), "Undo").quiet());
        }
        ActionKind::Step(label) => {
            row = row.child(Button::new(("today-old-step", old.id as u64), *label));
        }
        ActionKind::Approve { label, email } => {
            let approve = Button::new(("today-old-approve", old.id as u64), label.clone());
            if *email {
                row = row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(approve)
                        .child(Button::new(("today-old-no", old.id as u64), "No").plain()),
                );
            } else {
                row = row.child(approve);
            }
        }
    }
    row
}

/// Marks that Today was drawn in the frame just ended.
struct ShownFrame;

/// Whether this is the first drawing of Today after it was away.
fn first_draw(window: &mut Window) -> bool {
    window.with_global_id("today-shown".into(), |global_id, window| {
        window.with_element_state::<ShownFrame, _>(global_id, |state, _| {
            (state.is_none(), ShownFrame)
        })
    })
}

/// A row menu kept with the subscription that listens to it.
struct RowMenuEntry {
    menu: Entity<RowMenu>,
    _events: Subscription,
}

/// Whether a row in this state can be taken off Today for good.
fn can_delete(state: ItemState) -> bool {
    matches!(
        state,
        ItemState::Waiting | ItemState::NeedsLook | ItemState::Failed
    )
}

/// What a person did on a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TodayEvent {
    Approved(i64),
    Undone(i64),
    Deleted(i64),
    /// The row's name was clicked. Carries the sheet it opens.
    Opened(SheetRef),
    /// Open the email thread the row came from.
    OpenEmail(i64),
    /// Open the place where a person does what the row asks for.
    Step(PersonsStep),
}

impl EventEmitter<TodayEvent> for Today {}

impl Today {
    pub fn new(items: Vec<TodayItem>) -> Self {
        Self {
            items,
            scroll: ScrollHandle::new(),
            cursor: None,
            menu: None,
            open_menu_scene: false,
            clock_key: None,
            _clock: None,
            space: GlideSpace::new(),
            shown_pick: None,
            shown_rows: HashMap::new(),
            shown_groups: HashSet::new(),
            known_rows: HashSet::new(),
            lit_at: HashMap::new(),
            fade_at: HashMap::new(),
            shown_plan: None,
            plan_gen: 0,
            plan_tint: None,
            shown_action: None,
            action_gen: 0,
            action_leave: Leave::new(),
            room: Room::new(),
        }
    }

    /// Checks the words that follow the time in the rows with an email at each new minute,
    /// and draws again only when one of them changes.
    fn watch_clock(&mut self, key: String, cx: &mut Context<Self>) {
        if key.is_empty() {
            self.clock_key = None;
            self._clock = None;
            return;
        }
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
                    .update(cx, |today, cx| {
                        let now = now_seconds();
                        let key = email_time_key(&today.items, now);
                        if today.clock_key.as_ref() != Some(&key) {
                            today.clock_key = Some(key);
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

    /// The menu of the picked row, made the first time it is shown.
    fn ensure_menu(&mut self, cx: &mut Context<Self>) -> Entity<RowMenu> {
        if let Some(entry) = &self.menu {
            return entry.menu.clone();
        }
        let menu = cx.new(|cx| RowMenu::new(vec![RowMenuItem::new("Delete").dangerous()], cx));
        let events = cx.subscribe(&menu, |this, _, event: &RowMenuEvent, cx| {
            if let RowMenuEvent::Taken(0) = event {
                this.delete_picked(cx);
            }
        });
        self.menu = Some(RowMenuEntry {
            menu: menu.clone(),
            _events: events,
        });
        menu
    }

    /// The id of the picked row, the first row when no row is picked yet.
    fn picked_id(&self) -> Option<i64> {
        let index = self.cursor_index().unwrap_or(0);
        self.ordered_items().get(index).map(|item| item.id)
    }

    /// Tells whoever listens to take the picked row off Today, when it can be taken off.
    fn delete_picked(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.picked_id()
            && self
                .items
                .iter()
                .any(|item| item.id == id && can_delete(item.state))
        {
            cx.emit(TodayEvent::Deleted(id));
        }
    }

    /// Opens the picked item's menu, for pictures.
    pub fn open_menu_for_scene(&mut self, cx: &mut Context<Self>) {
        self.open_menu_scene = true;
        cx.notify();
    }

    /// Shows freshly read rows. A row already on screen keeps its place.
    pub fn set_items(&mut self, fresh: Vec<TodayItem>, cx: &mut Context<Self>) {
        let was_at = self.cursor_index();
        self.items = keep_places(&self.items, fresh);
        let mut moved = false;
        if let Some(cursor) = self.cursor
            && !self.items.iter().any(|item| item.id == cursor)
        {
            self.cursor = None;
            if let Some(at) = was_at {
                let next = {
                    let ordered = self.ordered_items();
                    (!ordered.is_empty()).then(|| {
                        let index = at.min(ordered.len() - 1);
                        ordered[index].id
                    })
                };
                self.cursor = next;
                moved = next.is_some();
            }
        }
        if moved
            && let Some(index) = self.cursor_index()
            && let Some(child) = self.row_child_indices().get(index)
        {
            self.scroll.scroll_to_item(*child);
        }
        cx.notify();
    }

    /// Whether there is no row at all.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// How many rows still ask a person to decide.
    pub fn waiting(&self) -> usize {
        self.items.iter().filter(|item| item.asks()).count()
    }

    /// Picks the row. Kept so the old drawer's callers keep working.
    pub fn toggle(&mut self, id: i64, cx: &mut Context<Self>) {
        self.mark(id, cx);
    }

    /// The rows grouped under their titles, in the order they show.
    fn groups(&self) -> Vec<(Group, Vec<&TodayItem>)> {
        GROUPS
            .iter()
            .filter_map(|&group| {
                let items: Vec<&TodayItem> = self
                    .items
                    .iter()
                    .filter(|item| Group::of(item.state) == group)
                    .collect();
                (!items.is_empty()).then_some((group, items))
            })
            .collect()
    }

    /// The rows in the order they show, group by group.
    fn ordered_items(&self) -> Vec<&TodayItem> {
        self.groups()
            .into_iter()
            .flat_map(|(_, items)| items)
            .collect()
    }

    /// The child index of each row in the scrolling list, group titles included.
    fn row_child_indices(&self) -> Vec<usize> {
        let mut indices = Vec::new();
        let mut child = 0usize;
        let mut previous: Option<Group> = None;
        for item in self.ordered_items() {
            let group = Group::of(item.state);
            if previous != Some(group) {
                child += 1;
                previous = Some(group);
            }
            indices.push(child);
            child += 1;
        }
        indices
    }

    /// Where the keyboard's row is among the rows in the order they show.
    fn cursor_index(&self) -> Option<usize> {
        self.cursor
            .and_then(|id| self.ordered_items().iter().position(|item| item.id == id))
    }

    /// The first row in view among the rows in the order they show.
    fn top_row_index(&self) -> usize {
        let indices = self.row_child_indices();
        if indices.is_empty() {
            return 0;
        }
        let top = self.scroll.top_item();
        let count = indices.iter().filter(|&&child| child < top).count();
        count.min(indices.len() - 1)
    }

    /// The last row in view among the rows in the order they show.
    fn bottom_row_index(&self) -> usize {
        let indices = self.row_child_indices();
        if indices.is_empty() {
            return 0;
        }
        let bottom = self.scroll.bottom_item();
        let count = indices.iter().filter(|&&child| child <= bottom).count();
        count.saturating_sub(1).min(indices.len() - 1)
    }

    /// Puts the keyboard on the row at `index`, or on the last row when there are fewer,
    /// and keeps that row in view.
    fn set_cursor(&mut self, index: usize, cx: &mut Context<Self>) {
        let indices = self.row_child_indices();
        if indices.is_empty() {
            return;
        }
        let index = index.min(indices.len() - 1);
        if let Some(item) = self.ordered_items().get(index) {
            self.cursor = Some(item.id);
        }
        self.scroll.scroll_to_item(indices[index]);
        cx.notify();
    }

    /// Moves the keyboard's row down by `by` rows, or up when `by` is negative, and keeps it
    /// in view. The first press puts it on the first row in view.
    pub fn move_cursor(&mut self, by: isize, cx: &mut Context<Self>) {
        let index = match self.cursor_index() {
            Some(index) => index.saturating_add_signed(by),
            None => self.top_row_index(),
        };
        self.set_cursor(index, cx);
    }

    /// Moves the keyboard's row a screenful down, or up when `down` is false. Without a
    /// row yet, it starts from the first one in view.
    pub fn move_cursor_page(&mut self, down: bool, cx: &mut Context<Self>) {
        let page = self
            .bottom_row_index()
            .saturating_sub(self.top_row_index())
            .max(1);
        let from = self.cursor_index().unwrap_or_else(|| self.top_row_index());
        let index = if down {
            from.saturating_add(page)
        } else {
            from.saturating_sub(page)
        };
        self.set_cursor(index, cx);
    }

    /// Puts the keyboard on the first row, or with `last` on the last one.
    pub fn move_cursor_to_end(&mut self, last: bool, cx: &mut Context<Self>) {
        self.set_cursor(if last { usize::MAX } else { 0 }, cx);
    }

    /// Picks the row the keyboard is on.
    pub fn toggle_cursor(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.cursor {
            self.mark(id, cx);
        }
    }

    /// The names of the rows that fall in the sight of Today now.
    pub fn names_in_sight(&self) -> Vec<String> {
        let items = self.ordered_items();
        if items.is_empty() {
            return Vec::new();
        }
        let first = self.top_row_index().min(items.len() - 1);
        let last = self.bottom_row_index().min(items.len() - 1).max(first);
        items[first..=last]
            .iter()
            .map(|item| item.name.clone())
            .collect()
    }

    /// The row the keyboard is on, by its id.
    pub fn marked(&self) -> Option<i64> {
        self.cursor
    }

    /// Marks the row with `id` for the keyboard and keeps it in view. Does nothing when
    /// there is no such row.
    pub fn mark(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(index) = self.ordered_items().iter().position(|item| item.id == id) {
            self.set_cursor(index, cx);
        }
    }

    /// Takes the keyboard off the rows.
    pub fn clear_cursor(&mut self, cx: &mut Context<Self>) {
        if self.cursor.take().is_some() {
            cx.notify();
        }
    }

    /// Approves the row. The row changes on screen at once and the decision is passed on to
    /// whoever listens.
    pub fn approve(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            if !item.asks() {
                return;
            }
            item.state = ItemState::Approved;
            item.approved = Some("just now".to_string());
            self.cursor = Some(id);
            cx.notify();
            cx.emit(TodayEvent::Approved(id));
        }
    }

    /// Takes an approval back. The row changes on screen at once and the decision is passed on
    /// to whoever listens. Does nothing unless the row is approved.
    pub fn undo(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            if item.state != ItemState::Approved || item.for_good {
                return;
            }
            item.state = ItemState::Waiting;
            item.approved = None;
            item.refused = None;
            self.cursor = Some(id);
            cx.notify();
            cx.emit(TodayEvent::Undone(id));
        }
    }

    /// Asks for the sheet of what a row is about. Does nothing when the row names none.
    pub fn open_sheet(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(about) = self
            .items
            .iter()
            .find(|item| item.id == id)
            .and_then(|item| item.about.clone())
        {
            cx.emit(TodayEvent::Opened(about));
        }
    }

    /// Asks to open the email thread a row came from.
    fn open_email(&mut self, thread: i64, cx: &mut Context<Self>) {
        cx.emit(TodayEvent::OpenEmail(thread));
    }
}

/// The clock of an email in a Today list line, or its day when it is not from today.
fn email_row_time(time: i64, now: i64) -> String {
    let at = local_time(time, None);
    let today = local_time(now, None);
    if at.day == today.day {
        clock_text(at.hour, at.minute)
    } else {
        time_text(time, now)
    }
}

/// The words under a quote that say where an email came from, when it is from today.
fn email_source_time(time: i64, now: i64) -> String {
    let at = local_time(time, None);
    let today = local_time(now, None);
    if at.day == today.day {
        format!("today at {}", clock_text(at.hour, at.minute))
    } else {
        time_text(time, now)
    }
}

/// A row with an email says under its name who it is from and when.
fn row_meta(item: &TodayItem, now: i64) -> String {
    if let Some(email) = &item.email {
        return format!(
            "Email from {}, {}",
            email.from,
            email_row_time(email.time, now)
        );
    }
    match (item.state, &item.approved) {
        (ItemState::Approved, Some(approved)) => format!("Approved {approved}"),
        (ItemState::Approved, None) => "Approved".to_string(),
        _ => item.meta.clone(),
    }
}

/// The quote, source, changes and open button of a row made from an email.
fn email_proof_view(
    item: &TodayItem,
    email: &TodayEmail,
    now: i64,
    cx: &mut Context<Today>,
) -> Div {
    let colors = cx.theme().colors;
    let mut view = div().flex().flex_col();
    let proof = item.proof.as_ref();
    let has_quote = proof.is_some_and(|proof| !proof.quote.is_empty());
    let mut block = div().border_t_1().border_color(colors.line).pt(px(16.0));
    if let Some(proof) = proof
        && !proof.quote.is_empty()
    {
        block = block.child(quoted(&proof.quote, cx));
    }
    block = block.child(
        div()
            .when(has_quote, |this| this.mt(px(3.0)))
            .text_body()
            .text_color(colors.soft)
            .child(format!(
                "Email from {}, {}",
                email.from,
                email_source_time(email.time, now)
            )),
    );
    view = view.child(block);
    let groups = changes_of(item);
    if !groups.is_empty() {
        let mut changes = div().mt(px(16.0)).flex().flex_col().gap(px(10.0));
        for group in groups {
            let mut block = div().flex().flex_col();
            if let Some(name) = &group.name {
                block = block.child(
                    div()
                        .mb(px(3.0))
                        .text_body()
                        .text_color(colors.soft)
                        .child(name.clone()),
                );
            }
            let mut grid = div()
                .grid()
                .grid_cols_max_content(2)
                .gap_x(px(18.0))
                .gap_y(px(5.0));
            for row in group.rows {
                let cleared = !row.now.is_empty() && row.then.is_empty();
                let value = match (row.now.is_empty(), cleared) {
                    (true, _) => row.then,
                    (false, true) => row.now,
                    (false, false) => format!("{} to {}", row.now, row.then),
                };
                grid = grid
                    .child(div().text_body().text_color(colors.soft).child(row.label))
                    .child(
                        div()
                            .text_body()
                            .text_color(colors.ink)
                            .when(cleared, |this| this.text_color(colors.soft).line_through())
                            .child(value),
                    );
            }
            changes = changes.child(block.child(grid));
        }
        view = view.child(changes);
    }
    let thread = email.thread;
    view = view.child(
        div().flex().mt(px(18.0)).child(
            Button::new("today-open-email", "Open the email")
                .plain()
                .icon(icons::MAIL)
                .on_click(cx.listener(move |this, _, _, cx| this.open_email(thread, cx))),
        ),
    );
    view
}

/// The proof beside the picked row, in the quiet look.
fn proof_view(proof: &Proof, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let has_quote = !proof.quote.is_empty() || !proof.source.is_empty();
    let has_facts = !proof.facts.is_empty();
    let has_lines = !proof.lines.is_empty();
    let mut view = div().flex().flex_col();
    if has_quote {
        let mut block = div().border_t_1().border_color(colors.line).pt(px(16.0));
        if !proof.quote.is_empty() {
            block = block.child(quoted(&proof.quote, cx));
        }
        if !proof.source.is_empty() {
            block = block.child(
                div()
                    .when(!proof.quote.is_empty(), |this| this.mt(px(3.0)))
                    .text_body()
                    .text_color(colors.soft)
                    .child(proof.source.clone()),
            );
        }
        view = view.child(block);
    }
    if has_facts {
        let mut facts = div()
            .mt(px(16.0))
            .grid()
            .grid_cols_max_content(2)
            .gap_x(px(18.0))
            .gap_y(px(5.0));
        for fact in &proof.facts {
            facts = facts
                .child(
                    div()
                        .text_body()
                        .text_color(colors.soft)
                        .child(fact.label.clone()),
                )
                .child(
                    div()
                        .text_body()
                        .text_color(colors.ink)
                        .child(fact.value.clone()),
                );
        }
        view = view.child(facts);
    }
    if has_lines {
        let mut rows = div()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(colors.line)
            .pt(px(6.0))
            .when(has_quote || has_facts, |this| this.mt(px(16.0)));
        for line in &proof.lines {
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .h(px(23.0))
                    .child(
                        div()
                            .flex_grow(1.1)
                            .flex_shrink_1()
                            .flex_basis(px(0.0))
                            .min_w_0()
                            .truncate()
                            .text_body()
                            .text_color(colors.ink)
                            .child(line.name.clone()),
                    )
                    .child(
                        div()
                            .flex_grow(1.0)
                            .flex_shrink_1()
                            .flex_basis(px(0.0))
                            .min_w_0()
                            .truncate()
                            .text_body()
                            .text_color(colors.soft)
                            .child(line.detail.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(60.0))
                            .text_right()
                            .whitespace_nowrap()
                            .text_body()
                            .text_color(colors.ink)
                            .child(line.amount.clone()),
                    ),
            );
        }
        view = view.child(rows);
    }
    if let Some(more) = proof.more.clone() {
        view = view.child(
            div()
                .mt(px(8.0))
                .text_body()
                .text_color(colors.soft)
                .child(more),
        );
    }
    view
}

fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// The words in the rows that depend on the time now.
fn email_time_key(items: &[TodayItem], now: i64) -> String {
    let mut key = String::new();
    for item in items {
        let Some(email) = &item.email else {
            continue;
        };
        key.push_str(&email_row_time(email.time, now));
        key.push('\n');
        key.push_str(&email_source_time(email.time, now));
        key.push('\n');
    }
    key
}

impl Render for Today {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.items.is_empty() {
            return div()
                .relative()
                .flex()
                .flex_1()
                .min_h_0()
                .size_full()
                .child(self.room.probe(cx.entity().downgrade()));
        }
        let colors = cx.theme().colors;
        let now = now_seconds();
        let clock_key = email_time_key(&self.items, now);
        self.watch_clock(clock_key, cx);
        let menu = self.ensure_menu(cx);
        let open_menu = std::mem::take(&mut self.open_menu_scene);
        let fresh = first_draw(window);
        let reduce = cx.reduce_motion();
        let now_at = cx.background_executor().now();
        let total_rows = self.ordered_items().len();
        let picked_index = self
            .cursor_index()
            .unwrap_or(0)
            .min(total_rows.saturating_sub(1));
        let picked_id = self.ordered_items().get(picked_index).map(|item| item.id);
        let pick_changed = self.shown_pick.is_some() && self.shown_pick != picked_id;
        self.shown_pick = picked_id;
        let current_rows: Vec<(i64, Group)> = self
            .ordered_items()
            .into_iter()
            .map(|item| (item.id, Group::of(item.state)))
            .collect();
        let current_groups: Vec<Group> = GROUPS
            .iter()
            .copied()
            .filter(|&group| self.items.iter().any(|item| Group::of(item.state) == group))
            .collect();
        let rows_changed = current_rows.len() != self.shown_rows.len()
            || current_rows
                .iter()
                .any(|(id, group)| self.shown_rows.get(id) != Some(group));
        let first_visible = self.top_row_index().min(total_rows.saturating_sub(1));
        let last_visible = self
            .bottom_row_index()
            .min(total_rows.saturating_sub(1))
            .max(first_visible);
        let first_wrapped = first_visible.saturating_sub(2);
        let last_wrapped = (last_visible + 2).min(total_rows.saturating_sub(1));
        let wrapped_ids: HashSet<i64> = current_rows[first_wrapped..=last_wrapped]
            .iter()
            .map(|(id, _)| *id)
            .collect();
        let mut moved_ids = HashSet::new();
        let mut new_groups = HashSet::new();
        if fresh {
            self.shown_rows = current_rows.iter().copied().collect();
            self.shown_groups = current_groups.iter().copied().collect();
            self.known_rows
                .extend(current_rows.iter().map(|(id, _)| *id));
            self.lit_at.clear();
            self.fade_at.clear();
        } else {
            self.lit_at.retain(|id, at| {
                wrapped_ids.contains(id) && now_at.saturating_duration_since(*at) < LIT
            });
            self.fade_at.retain(|id, at| {
                wrapped_ids.contains(id) && now_at.saturating_duration_since(*at) < QUICK
            });
            for &(id, group) in &current_rows {
                if let Some(previous) = self.shown_rows.get(&id)
                    && *previous != group
                {
                    moved_ids.insert(id);
                }
            }
            for (index, &(id, _)) in current_rows.iter().enumerate() {
                if self.shown_rows.contains_key(&id) {
                    continue;
                }
                if index >= first_visible && index <= last_visible {
                    self.fade_at.insert(id, now_at);
                    if !self.known_rows.contains(&id) && !reduce {
                        self.lit_at.insert(id, now_at);
                    }
                }
                self.known_rows.insert(id);
            }
            for &group in &current_groups {
                if !self.shown_groups.contains(&group) {
                    new_groups.insert(group);
                }
            }
            self.shown_rows = current_rows.iter().copied().collect();
            self.shown_groups = current_groups.iter().copied().collect();
        }
        let snap = !fresh && pick_changed && !rows_changed;
        let picked = self.ordered_items().get(picked_index).copied().cloned();
        let plan = picked.as_ref().map(|picked| {
            let (plan_text, plan_color) = match picked.state {
                ItemState::Waiting | ItemState::NeedsLook => (picked.plan.clone(), colors.wait),
                ItemState::Approved => (
                    picked.done.clone().unwrap_or_else(|| picked.plan.clone()),
                    colors.ink,
                ),
                ItemState::Failed => (picked.plan.clone(), colors.bad),
                ItemState::Held => (picked.plan.clone(), colors.soft_on),
            };
            let plan_pick_changed = self
                .shown_plan
                .as_ref()
                .is_none_or(|(id, _)| *id != picked.id);
            let plan_words_changed = self
                .shown_plan
                .as_ref()
                .is_some_and(|(id, words)| *id == picked.id && *words != plan_text);
            let mut plan_skip = true;
            if fresh || plan_pick_changed {
                self.plan_gen = self.plan_gen.wrapping_add(1);
                self.plan_tint = Some(Tint::new(plan_color));
            } else {
                if plan_words_changed {
                    self.plan_gen = self.plan_gen.wrapping_add(1);
                    plan_skip = false;
                }
                let tint = self.plan_tint.get_or_insert_with(|| Tint::new(plan_color));
                tint.set(plan_color, now_at, reduce);
                if tint.moving(now_at) {
                    window.request_animation_frame();
                }
            }
            self.shown_plan = Some((picked.id, plan_text.clone()));
            let plan_color_now = self
                .plan_tint
                .map(|tint| tint.color(now_at))
                .unwrap_or(plan_color);
            (plan_text, plan_skip, plan_color_now)
        });
        let action = picked.as_ref().map(|picked| {
            let step = picked.step.as_ref();
            let kind = match picked.state {
                ItemState::Waiting | ItemState::NeedsLook if step.is_some() => {
                    step.and_then(step_button).map(ActionKind::Step)
                }
                ItemState::Waiting | ItemState::NeedsLook => {
                    let label = match picked.count {
                        Some(count) if count > 1 => format!("Approve {count}"),
                        _ => "Approve".to_string(),
                    };
                    Some(ActionKind::Approve {
                        label,
                        email: picked.email.is_some(),
                    })
                }
                ItemState::Approved if picked.for_good => None,
                ItemState::Approved => Some(ActionKind::Undo),
                ItemState::Held | ItemState::Failed => None,
            };
            let pick_changed = fresh
                || self
                    .shown_action
                    .as_ref()
                    .is_none_or(|(id, _)| *id != picked.id);
            let mut skip = true;
            if pick_changed {
                self.action_leave = Leave::new();
                self.action_gen = self.action_gen.wrapping_add(1);
                self.shown_action = Some((picked.id, kind.clone()));
            } else {
                let old = self.shown_action.as_ref().and_then(|(_, old)| old.clone());
                if old != kind {
                    match (&old, &kind) {
                        (Some(old_kind), Some(_)) => {
                            self.action_leave.show(ActionOld {
                                id: picked.id,
                                kind: old_kind.clone(),
                            });
                            self.action_leave.close(cx);
                            self.action_gen = self.action_gen.wrapping_add(1);
                            skip = false;
                        }
                        (None, Some(_)) => {
                            self.action_gen = self.action_gen.wrapping_add(1);
                            skip = false;
                        }
                        (Some(_), None) => {
                            self.action_leave = Leave::new();
                            self.action_gen = self.action_gen.wrapping_add(1);
                        }
                        (None, None) => {}
                    }
                    self.shown_action = Some((picked.id, kind.clone()));
                }
            }
            (kind, skip)
        });
        let old_action: Option<AnyElement> = self
            .action_leave
            .draw(
                ("today-action-old", self.action_gen),
                Side::None,
                |old, _open| old_action_view(old),
            )
            .map(IntoElement::into_any_element);
        let space = self.space.clone();
        let scroll_offset = self.scroll.offset();
        let groups = self.groups();
        let wide = self.room.width(window) >= 1000.0;
        let side_width = if wide { 330.0 } else { 264.0 };

        let mut list_children = Vec::new();
        let mut row_index = 0usize;
        for (group, items) in &groups {
            let title = div()
                .pt(px(14.0))
                .pb(px(5.0))
                .pl(px(10.0))
                .text_meta()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.soft)
                .child(group.title());
            let title = Appear::new(("today-group-appear", group.key() as u64), title)
                .skip(!new_groups.contains(group));
            list_children.push(
                space
                    .glide(("today-group", group.key() as u64), title)
                    .ground(colors.bg)
                    .skip(snap)
                    .into_any_element(),
            );
            for (in_group, item) in items.iter().enumerate() {
                let index = row_index;
                let is_picked = picked_index == index;
                let next_picked = in_group + 1 < items.len() && picked_index == index + 1;
                let last_in_group = in_group + 1 == items.len();
                let meta = row_meta(item, now);
                let mark = match item.state {
                    ItemState::NeedsLook => Some(MarkKind::Look),
                    ItemState::Failed => Some(MarkKind::Fail),
                    _ => None,
                };
                let id = item.id;
                let amount = item.amount.clone().unwrap_or_default();
                let first_line = div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(px(6.0))
                            .when_some(mark, |this, kind| this.child(Mark::new(kind)))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_name()
                                    .text_color(colors.ink)
                                    .child(item.name.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .text_body()
                            .text_color(colors.ink)
                            .child(amount),
                    );
                let mut row = div()
                    .id(("today-row", id as u64))
                    .flex()
                    .flex_col()
                    .pt(px(7.0))
                    .pb(px(8.0))
                    .px(px(10.0))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.mark(id, cx)))
                    .child(first_line)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_body()
                            .text_color(colors.soft)
                            .child(meta),
                    );
                if !last_in_group && !is_picked && !next_picked {
                    row = row.border_b_1().border_color(colors.line);
                }
                if is_picked {
                    row = row.bg(colors.pick).rounded(px(CORNER_CONTROL));
                } else {
                    row = row.hover(move |style| style.bg(colors.hover));
                }
                if index >= first_wrapped && index <= last_wrapped {
                    let fading = self.fade_at.contains_key(&id);
                    let lit = self.lit_at.contains_key(&id);
                    let content = if lit {
                        let body = div().flex().flex_col().w_full().child(Lit::new(
                            ("today-lit", id as u64),
                            colors.pick,
                            row,
                        ));
                        if fading {
                            Appear::new(("today-appear", id as u64), body).into_any_element()
                        } else {
                            body.into_any_element()
                        }
                    } else if fading {
                        Appear::new(("today-appear", id as u64), row).into_any_element()
                    } else {
                        row.into_any_element()
                    };
                    list_children.push(
                        space
                            .glide(("today-row-glide", id as u64), content)
                            .ground(colors.bg)
                            .on_top(!fresh && moved_ids.contains(&id))
                            .skip(snap)
                            .into_any_element(),
                    );
                } else {
                    list_children.push(row.into_any_element());
                }
                row_index += 1;
            }
        }

        let list = div()
            .id("today-list")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(side_width))
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .border_r_1()
            .border_color(colors.line)
            .px(px(8.0))
            .pb(px(8.0))
            .children(list_children);
        let side = space.frame(scroll_offset, list);

        let Some(picked) = picked else {
            return div()
                .relative()
                .flex()
                .flex_1()
                .min_h_0()
                .child(side)
                .child(self.room.probe(cx.entity().downgrade()));
        };
        let Some((plan_text, plan_skip, plan_color_now)) = plan else {
            return div()
                .relative()
                .flex()
                .flex_1()
                .min_h_0()
                .child(side)
                .child(self.room.probe(cx.entity().downgrade()));
        };
        let open_menu = open_menu && can_delete(picked.state);
        let picked_id = picked.id;
        let mut title = div()
            .id(("today-title", picked.id as u64))
            .flex_1()
            .min_w_0()
            .text_title()
            .text_color(colors.ink);
        if picked.about.is_some() {
            title = title
                .cursor_pointer()
                .hover(|style| style.underline())
                .on_click(cx.listener(move |this, _, _, cx| this.open_sheet(picked_id, cx)));
        }
        let title = title.child(picked.name.clone());
        let mut title_line = div().flex().items_center().gap(px(8.0)).child(title);
        if can_delete(picked.state) {
            title_line = title_line.child(menu.clone());
        }

        let plan = div()
            .mt(px(3.0))
            .text_plan()
            .text_color(plan_color_now)
            .child(plan_text.clone());
        let plan = Appear::new(("today-plan", self.plan_gen), plan).skip(plan_skip);

        let mut content = div()
            .flex()
            .flex_col()
            .child(title_line)
            .child(plan)
            .when_some(picked.refused.clone(), |this, refused| {
                this.child(
                    div()
                        .mt(px(2.0))
                        .text_meta()
                        .text_color(colors.bad)
                        .child(refused),
                )
            });

        let action_kind = action.as_ref().and_then(|(kind, _)| kind.as_ref());
        let action_skip = action.as_ref().is_some_and(|(_, skip)| *skip);
        let new_action: Option<AnyElement> = match action_kind {
            Some(ActionKind::Approve { label, email }) => {
                let id = picked.id;
                let approve = Button::new(("today-approve", id as u64), label.clone()).on_click(
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.approve(id, cx);
                    }),
                );
                if *email {
                    Some(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(approve)
                            .child(Button::new(("today-no", id as u64), "No").plain().on_click(
                                cx.listener(move |_this, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(TodayEvent::Deleted(id));
                                }),
                            ))
                            .into_any_element(),
                    )
                } else {
                    Some(approve.into_any_element())
                }
            }
            Some(ActionKind::Step(label)) => {
                let step = picked.step.clone();
                Some(
                    Button::new(("today-step", picked.id as u64), *label)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(step) = step.clone() {
                                cx.emit(TodayEvent::Step(step));
                            }
                        }))
                        .into_any_element(),
                )
            }
            Some(ActionKind::Undo) => {
                let id = picked.id;
                Some(
                    Button::new(("today-undo", id as u64), "Undo")
                        .quiet()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.undo(id, cx);
                        }))
                        .into_any_element(),
                )
            }
            None => None,
        };
        if new_action.is_some() || old_action.is_some() {
            let mut area = div()
                .relative()
                .flex()
                .items_center()
                .gap(px(4.0))
                .mt(px(14.0))
                .mb(px(18.0));
            if let Some(old) = old_action {
                area = area.child(div().absolute().top_0().left_0().child(old));
            }
            if let Some(new) = new_action {
                area = area.child(
                    Appear::new(
                        ("today-action", self.action_gen),
                        div().flex().items_center().gap(px(4.0)).child(new),
                    )
                    .skip(action_skip),
                );
            }
            content = content.child(area);
        }
        if let Some(email) = picked.email.clone() {
            content = content.child(email_proof_view(&picked, &email, now, cx));
        } else if let Some(proof) = picked.proof.as_ref() {
            content = content.child(proof_view(proof, cx));
        }

        let pane = div()
            .id("today-pane")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(26.0))
            .py(px(20.0))
            .child(content);

        if open_menu {
            let handle = menu.focus_handle(cx);
            window.defer(cx, move |window, cx| {
                handle.focus(window, cx);
                handle.dispatch_action(&blank_ui::row_menu::Activate, window, cx);
            });
        }

        div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(side)
            .child(pane)
            .child(self.room.probe(cx.entity().downgrade()))
            .size_full()
    }
}
