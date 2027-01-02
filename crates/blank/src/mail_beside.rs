//! What stands beside an open thread for the AI: a suggestion, its reading, or an address
//! the workspace does not know yet.

use blank_core::{AiState, ItemState, TodayItem};
use blank_protocol::{MailBeside, MailBesideOf, MailParty, MailReadByAiOf, Mailbox};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles};
use gpui::{
    App, Context, Entity, IntoElement, Render, Subscription, Window, div, prelude::*, px, relative,
};

use crate::store::Store;

/// How wide it is beside a letter.
pub(crate) const WIDTH: f32 = 318.0;

/// One change a suggestion would make, as its label and old and new values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChangeRow {
    pub label: String,
    pub now: String,
    pub then: String,
}

/// The changes of one suggestion, under a record's name when it changes several records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChangeGroup {
    pub name: Option<String>,
    pub rows: Vec<ChangeRow>,
}

/// The fields and changes of one suggestion, grouped by record when there are several.
pub(crate) fn changes_of(item: &TodayItem) -> Vec<ChangeGroup> {
    let mut facts = Vec::new();
    if let Some(proof) = &item.proof {
        for fact in &proof.facts {
            facts.push(ChangeRow {
                label: fact.label.clone(),
                now: String::new(),
                then: fact.value.clone(),
            });
        }
    }
    if item.lines.is_empty() {
        return if facts.is_empty() {
            Vec::new()
        } else {
            vec![ChangeGroup {
                name: None,
                rows: facts,
            }]
        };
    }
    let mut records: Vec<String> = Vec::new();
    for line in &item.lines {
        if !records.contains(&line.record) {
            records.push(line.record.clone());
        }
    }
    let named = records.len() > 1;
    if !named {
        let mut rows = facts;
        for line in &item.lines {
            rows.push(ChangeRow {
                label: line.field.clone(),
                now: line.now.clone(),
                then: line.then.clone(),
            });
        }
        return vec![ChangeGroup { name: None, rows }];
    }
    let mut groups = Vec::new();
    if !facts.is_empty() {
        groups.push(ChangeGroup {
            name: None,
            rows: facts,
        });
    }
    for record in records {
        let rows = item
            .lines
            .iter()
            .filter(|line| line.record == record)
            .map(|line| ChangeRow {
                label: line.field.clone(),
                now: line.now.clone(),
                then: line.then.clone(),
            })
            .collect::<Vec<_>>();
        if !rows.is_empty() {
            groups.push(ChangeGroup {
                name: Some(record),
                rows,
            });
        }
    }
    groups
}

/// The name a stranger is shown by, and the short name the button uses when it has one.
pub(crate) fn stranger_names(party: &MailParty) -> (String, String) {
    let address = party.address.trim().to_string();
    let named = party
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    match named {
        Some(name) => {
            let first = name.split_whitespace().next().unwrap_or(name).to_string();
            (name.to_string(), first)
        }
        None => (address.clone(), address),
    }
}

/// What one click is doing while its call is under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Busy {
    Approve,
    Undo,
    No,
    Read,
    Add,
}

/// What the store is asked to decide beside an email.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StoreAction {
    Approve,
    Undo,
}

/// What stands in the column beside a thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Waiting,
    Approved,
    Reading,
    Stranger,
    NotRead,
}

/// The column on the right of an open thread.
pub struct MailBesideView {
    store: Option<Entity<Store>>,
    observation: Option<Subscription>,
    thread: Option<i64>,
    current: Option<MailBeside>,
    loading: bool,
    seq: u64,
    local_reading: bool,
    busy: Option<Busy>,
    waiting_store: Option<StoreAction>,
    check_after: Option<StoreAction>,
    error: bool,
    preview_ready: Option<bool>,
    seen_mailbox: Option<Mailbox>,
    seen_heard: u64,
    seen_today: Vec<TodayItem>,
    /// Whether it stands under the letter, because there is no room for it beside.
    under: bool,
}

impl MailBesideView {
    /// Puts it under the letter, or beside it again.
    pub fn set_under(&mut self, under: bool) {
        self.under = under;
    }

    /// A column with nothing to show yet.
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            store: None,
            observation: None,
            thread: None,
            current: None,
            loading: false,
            seq: 0,
            local_reading: false,
            busy: None,
            waiting_store: None,
            check_after: None,
            error: false,
            preview_ready: None,
            seen_mailbox: None,
            seen_heard: 0,
            seen_today: Vec::new(),
            under: false,
        }
    }

    /// Hands the view the workspace's store.
    pub fn set_store(&mut self, store: Entity<Store>, cx: &mut Context<Self>) {
        if self.store.as_ref() == Some(&store) {
            return;
        }
        self.store = Some(store.clone());
        let (mailbox, today) = {
            let seen = store.read(cx);
            (seen.mailbox().cloned(), seen.today().to_vec())
        };
        self.seen_mailbox = mailbox;
        self.seen_heard = store.read(cx).mail_heard();
        self.seen_today = today;
        self.observation = Some(cx.observe(&store, |this, store, cx| {
            this.store_changed(&store, cx);
        }));
        self.preview_ready = None;
        if self.thread.is_some() {
            self.refresh(cx);
        }
        cx.notify();
    }

    /// Shows the column for `thread`.
    pub fn show(&mut self, thread: i64, cx: &mut Context<Self>) {
        if self.thread == Some(thread) && (self.current.is_some() || self.loading) {
            return;
        }
        self.thread = Some(thread);
        self.current = None;
        self.loading = false;
        self.seq = self.seq.wrapping_add(1);
        self.local_reading = false;
        self.busy = None;
        self.waiting_store = None;
        self.check_after = None;
        self.error = false;
        self.refresh(cx);
        cx.notify();
    }

    /// Takes the column away.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if self.thread.is_none() && self.current.is_none() {
            return;
        }
        self.thread = None;
        self.current = None;
        self.loading = false;
        self.seq = self.seq.wrapping_add(1);
        self.local_reading = false;
        self.busy = None;
        self.waiting_store = None;
        self.check_after = None;
        self.error = false;
        cx.notify();
    }

    /// Shows `beside` without a server, for pictures of the screens.
    pub fn preview(
        &mut self,
        thread: i64,
        beside: MailBeside,
        ai_ready: bool,
        cx: &mut Context<Self>,
    ) {
        self.thread = Some(thread);
        self.current = Some(beside);
        self.loading = false;
        self.local_reading = false;
        self.busy = None;
        self.waiting_store = None;
        self.check_after = None;
        self.error = false;
        self.preview_ready = Some(ai_ready);
        cx.notify();
    }

    /// Whether the column is shown at all for the open thread.
    pub fn visible(&self, cx: &App) -> bool {
        self.side(cx).is_some()
    }

    fn ai_ready(&self, cx: &App) -> bool {
        if let Some(ready) = self.preview_ready {
            return ready;
        }
        self.store
            .as_ref()
            .is_some_and(|store| ai_ready_in(store.read(cx)))
    }

    fn side(&self, cx: &App) -> Option<Side> {
        self.thread?;
        let beside = self.current.as_ref()?;
        if let Some(item) = &beside.suggestion {
            if item.asks() {
                return Some(Side::Waiting);
            }
            if item.state == ItemState::Approved {
                return Some(Side::Approved);
            }
        }
        if beside.reading || self.local_reading {
            return Some(Side::Reading);
        }
        if self.ai_ready(cx) {
            if beside.stranger.is_some() {
                return Some(Side::Stranger);
            }
            if !beside.read {
                return Some(Side::NotRead);
            }
        }
        None
    }

    /// Asks the server what stands beside the open thread.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (Some(thread), Some(store)) = (self.thread, self.store.clone()) else {
            return;
        };
        let Some(task) = store.read(cx).mail_beside(MailBesideOf { thread }, cx) else {
            return;
        };
        self.seq = self.seq.wrapping_add(1);
        let seq = self.seq;
        self.loading = true;
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if seq != this.seq || this.thread != Some(thread) {
                    return;
                }
                this.loading = false;
                this.loaded(result, cx);
            })
            .ok();
        })
        .detach();
    }

    fn loaded(&mut self, result: anyhow::Result<MailBeside>, cx: &mut Context<Self>) {
        self.local_reading = false;
        let check = self.check_after.take();
        match result {
            Ok(beside) => {
                self.current = Some(beside);
                self.error = match check {
                    Some(StoreAction::Approve) => !self
                        .current
                        .as_ref()
                        .and_then(|beside| beside.suggestion.as_ref())
                        .is_some_and(|item| item.state == ItemState::Approved),
                    Some(StoreAction::Undo) => !self
                        .current
                        .as_ref()
                        .and_then(|beside| beside.suggestion.as_ref())
                        .is_some_and(TodayItem::asks),
                    None => false,
                };
            }
            Err(_) => {
                self.error = true;
            }
        }
        cx.notify();
    }

    fn store_changed(&mut self, store: &Entity<Store>, cx: &mut Context<Self>) {
        let (mailbox, today, store_busy) = {
            let store = store.read(cx);
            (
                store.mailbox().cloned(),
                store.today().to_vec(),
                store.is_busy(),
            )
        };
        let heard = store.read(cx).mail_heard();
        let changed =
            heard != self.seen_heard || mailbox != self.seen_mailbox || today != self.seen_today;
        self.seen_heard = heard;
        self.seen_mailbox = mailbox;
        self.seen_today = today;
        if let Some(action) = self.waiting_store
            && !store_busy
        {
            self.waiting_store = None;
            self.busy = None;
            self.check_after = Some(action);
            self.refresh(cx);
        } else if changed && self.busy.is_none() && self.waiting_store.is_none() {
            self.refresh(cx);
        }
        cx.notify();
    }

    /// Approves the suggestion beside the thread.
    fn approve(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(id) = self.suggestion_id() else {
            return;
        };
        let Some(store) = self.store.clone() else {
            self.error = true;
            cx.notify();
            return;
        };
        self.error = false;
        self.busy = Some(Busy::Approve);
        self.waiting_store = Some(StoreAction::Approve);
        cx.notify();
        store.update(cx, |store, cx| store.approve(id, cx));
        let started = store.read(cx).is_busy();
        if !started {
            self.waiting_store = None;
            self.busy = None;
            self.check_after = Some(StoreAction::Approve);
            self.refresh(cx);
            cx.notify();
        }
    }

    /// Takes the approval back.
    fn undo(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(id) = self.suggestion_id() else {
            return;
        };
        let Some(store) = self.store.clone() else {
            self.error = true;
            cx.notify();
            return;
        };
        self.error = false;
        self.busy = Some(Busy::Undo);
        self.waiting_store = Some(StoreAction::Undo);
        cx.notify();
        store.update(cx, |store, cx| store.undo(id, cx));
        let started = store.read(cx).is_busy();
        if !started {
            self.waiting_store = None;
            self.busy = None;
            self.check_after = Some(StoreAction::Undo);
            self.refresh(cx);
            cx.notify();
        }
    }

    /// Says no to the suggestion. No second question.
    fn decline(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(id) = self.suggestion_id() else {
            return;
        };
        let Some(store) = self.store.clone() else {
            self.error = true;
            cx.notify();
            return;
        };
        let asked = store.update(cx, |store, cx| store.withdraw(id, cx));
        let Some(asked) = asked else {
            self.error = true;
            cx.notify();
            return;
        };
        self.error = false;
        self.busy = Some(Busy::No);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |this, cx| {
                this.busy = None;
                match result {
                    Ok(decided) if decided.done => {
                        this.error = false;
                        this.refresh(cx);
                    }
                    Ok(_) | Err(_) => {
                        this.error = true;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks the AI to read the open thread now, adding `add` when one was named.
    fn read_now(&mut self, add: Option<String>, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(thread) = self.thread else {
            return;
        };
        let Some(store) = self.store.clone() else {
            self.error = true;
            cx.notify();
            return;
        };
        let was_add = add.is_some();
        let asked = store.read(cx).mail_read_by_ai(
            MailReadByAiOf {
                threads: vec![thread],
                add,
            },
            cx,
        );
        let Some(asked) = asked else {
            self.error = true;
            cx.notify();
            return;
        };
        self.error = false;
        self.busy = Some(if was_add { Busy::Add } else { Busy::Read });
        self.local_reading = true;
        self.seq = self.seq.wrapping_add(1);
        self.loading = false;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |this, cx| {
                if this.thread != Some(thread) {
                    return;
                }
                this.busy = None;
                match result {
                    Ok(_) => {
                        this.refresh(cx);
                    }
                    Err(_) => {
                        this.local_reading = false;
                        this.error = true;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn suggestion_id(&self) -> Option<i64> {
        self.current
            .as_ref()
            .and_then(|beside| beside.suggestion.as_ref())
            .map(|item| item.id)
    }

    fn error_line(&self, colors: &blank_theme::ThemeColors) -> Option<gpui::Div> {
        self.error.then(|| {
            div()
                .mt(px(10.0))
                .text_meta()
                .text_color(colors.bad)
                .child("That didn't work. Try again.")
        })
    }

    fn changes_view(&self, item: &TodayItem, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let colors = cx.theme().colors;
        let groups = changes_of(item);
        if groups.is_empty() {
            return None;
        }
        let mut view = div().flex().flex_col().gap(px(12.0));
        for group in groups {
            let mut block = div().flex().flex_col();
            if let Some(name) = &group.name {
                block = block.child(
                    div()
                        .mb(px(4.0))
                        .text_body()
                        .text_color(colors.soft)
                        .child(name.clone()),
                );
            }
            let mut grid = div()
                .grid()
                .grid_cols_max_content(2)
                .gap_x(px(24.0))
                .gap_y(px(6.0));
            for row in group.rows {
                grid = grid.child(div().text_body().text_color(colors.soft).child(row.label));
                let mut value = div().flex().flex_wrap().items_baseline().gap_x(px(7.0));
                if !row.now.is_empty() {
                    value = value.child(
                        div()
                            .min_w_0()
                            .text_body()
                            .text_color(colors.soft)
                            .line_through()
                            .child(row.now),
                    );
                }
                if !row.then.is_empty() {
                    let then = div().min_w_0().text_body().text_color(colors.ink);
                    value = value.child(then.child(row.then));
                }
                grid = grid.child(value);
            }
            view = view.child(block.child(grid));
        }
        Some(view)
    }
}

/// Whether the person may ask the AI and has one ready.
pub(crate) fn ai_ready_in(store: &Store) -> bool {
    store.ai_allowed()
        && store
            .ai()
            .is_some_and(|standing| standing.state == AiState::Ready)
}

impl Render for MailBesideView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let Some(side) = self.side(cx) else {
            return div().id("mail-beside");
        };
        let Some(beside) = self.current.clone() else {
            return div().id("mail-beside");
        };
        let mut content = div().flex().flex_col();
        match side {
            Side::Waiting => {
                let item = beside.suggestion.as_ref().expect("waiting suggestion");
                content = content
                    .child(
                        div()
                            .text_meta()
                            .text_color(colors.soft)
                            .child("Waiting for you"),
                    )
                    .child(
                        div()
                            .mt(px(8.0))
                            .text_plan()
                            .text_color(colors.wait)
                            .child(item.plan.clone()),
                    );
                if let Some(changes) = self.changes_view(item, cx) {
                    content = content.child(div().mt(px(18.0)).child(changes));
                }
                let busy = self.busy.is_some();
                content = content.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .mt(px(18.0))
                        .child(
                            Button::new("mail-beside-approve", "Approve")
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, _, cx| this.approve(cx))),
                        )
                        .child(
                            Button::new("mail-beside-no", "No")
                                .plain()
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, _, cx| this.decline(cx))),
                        ),
                );
            }
            Side::Approved => {
                let item = beside.suggestion.as_ref().expect("approved suggestion");
                let words = item.done.clone().unwrap_or_else(|| item.plan.clone());
                let busy = self.busy.is_some();
                content = content
                    .child(div().text_plan().text_color(colors.ink).child(words))
                    .child(
                        div().flex().mt(px(16.0)).child(
                            Button::new("mail-beside-undo", "Undo")
                                .plain()
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
                        ),
                    );
            }
            Side::Reading => {
                content = content.child(
                    div()
                        .text_body()
                        .text_color(colors.ink)
                        .child("Your AI is reading it."),
                );
            }
            Side::Stranger => {
                let stranger = beside.stranger.as_ref().expect("stranger");
                let (name, first) = stranger_names(stranger);
                // A bare address is too long for a button, and it is written right above.
                let add = if first.contains('@') || first.chars().count() > 20 {
                    "Add".to_string()
                } else {
                    format!("Add {first}")
                };
                let address = stranger.address.clone();
                let busy = self.busy.is_some();
                content =
                    content
                        .child(
                            div()
                                .text_body()
                                .text_color(colors.ink)
                                .child(format!("{name} isn't in Blank yet.")),
                        )
                        .child(div().flex().mt(px(14.0)).child(
                            Button::new("mail-beside-add", add).disabled(busy).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.read_now(Some(address.clone()), cx);
                                }),
                            ),
                        ));
            }
            Side::NotRead => {
                let busy = self.busy.is_some();
                content = content.child(
                    div().flex().child(
                        Button::new("mail-beside-read", "Let the AI read it")
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| this.read_now(None, cx))),
                    ),
                );
            }
        }
        if let Some(error) = self.error_line(&colors) {
            content = content.child(error);
        }
        div()
            .id("mail-beside")
            .flex_none()
            .map(|this| match self.under {
                true => this
                    .w_full()
                    .max_h(relative(0.45))
                    .pb(px(18.0))
                    .border_t_1(),
                false => this.w(px(WIDTH)).h_full().border_l_1(),
            })
            .overflow_y_scroll()
            .border_color(colors.line)
            .px(px(20.0))
            .pt(px(18.0))
            .child(content)
    }
}
