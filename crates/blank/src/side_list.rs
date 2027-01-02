//! The list at the left of Today and of the scheduled actions: how its rows look, and how
//! they move when one of them comes, goes or changes its group.

use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
    ops::RangeInclusive,
    time::Instant,
};

use blank_theme::ActiveTheme;
use blank_ui::{
    TextStyles, icons,
    motion::{Appear, GlideSpace, LIT, Lit, QUICK},
    sizes::CORNER_CONTROL,
};
use gpui::{
    AnyElement, App, Div, ElementId, FontWeight, Pixels, Point, SharedString, Stateful, Window,
    div, prelude::*, px, svg,
};

/// How wide the list is in a view that is `room` wide.
pub fn side_width(room: f32) -> f32 {
    if room >= 900.0 { 318.0 } else { 264.0 }
}

/// How large the mark before a name is.
pub const ROW_MARK: f32 = 13.0;

/// The title over a group of rows.
pub fn group_title(title: &'static str, cx: &App) -> Div {
    div()
        .pt(px(14.0))
        .pb(px(5.0))
        .pl(px(10.0))
        .text_meta()
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.theme().colors.soft)
        .child(title)
}

/// One row: its name with a mark before it and a figure at its right, and a quiet line.
pub struct SideRow {
    pub id: ElementId,
    pub name: SharedString,
    pub mark: Option<AnyElement>,
    pub amount: Option<SharedString>,
    pub meta: SharedString,
    /// Whether the quiet line is a time that is still to come or was missed, which a clock
    /// before it tells.
    pub timed: bool,
    /// Whether it is the row that is opened.
    pub picked: bool,
    /// Whether a line stands between it and the next one.
    pub ruled: bool,
}

impl SideRow {
    /// Draws the row. `below` stands under the quiet line.
    pub fn draw(self, below: Option<AnyElement>, cx: &App) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let name = div()
            .min_w_0()
            .truncate()
            .text_name()
            .text_color(colors.ink)
            .child(self.name);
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
                    .gap(px(7.0))
                    .children(self.mark)
                    .child(name),
            )
            .children(self.amount.map(|amount| {
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_body()
                    .text_color(colors.ink)
                    .child(amount)
            }));
        let quiet = if self.picked {
            colors.soft_on
        } else {
            colors.soft
        };
        let clock = svg().data(icons::CLOCK).flex_none().size(px(ROW_MARK));
        div()
            .id(self.id)
            .flex()
            .flex_col()
            .pt(px(7.0))
            .pb(px(if self.ruled { 7.0 } else { 8.0 }))
            .px(px(10.0))
            .cursor_pointer()
            .when(self.ruled, |row| row.border_b_1().border_color(colors.line))
            .map(|row| match self.picked {
                true => row.bg(colors.pick).rounded(px(CORNER_CONTROL)),
                false => row.hover(move |style| style.bg(colors.hover)),
            })
            .child(first_line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .min_w_0()
                    .text_body()
                    .text_color(quiet)
                    .when(self.timed, |line| line.child(clock.text_color(quiet)))
                    .child(div().min_w_0().truncate().child(self.meta)),
            )
            .children(below)
    }
}

/// Marks that a list was drawn in the frame just ended.
struct ShownFrame;

/// Whether this is the first drawing of the list named `name` after it was away.
pub fn first_draw(name: &'static str, window: &mut Window) -> bool {
    window.with_global_id(name.into(), |global_id, window| {
        window.with_element_state::<ShownFrame, _>(global_id, |state, _| {
            (state.is_none(), ShownFrame)
        })
    })
}

/// What a list remembers of its last drawing, so that rows glide to their new places and new
/// ones show that they are new. `G` is the group a row stands in.
pub struct ListMotion<G> {
    space: GlideSpace,
    /// The row that was opened on the last drawing, to tell a pick from a change of the list.
    pick: Option<i64>,
    /// The rows and groups of the last drawing.
    rows: Vec<(i64, G)>,
    /// Rows that were shown at least once, to tell new rows from returning ones.
    known: HashSet<i64>,
    /// Rows whose new-row colour and fade-in are still running.
    lit_at: HashMap<i64, Instant>,
    fade_at: HashMap<i64, Instant>,
    /// Rows that changed their group on this drawing.
    moved: HashSet<i64>,
    /// Groups that are new on this drawing.
    new_groups: HashSet<G>,
    snap: bool,
    /// Whether the next drawing shows other rows than before, as after a search.
    anew: bool,
    /// Whether the next drawing puts every row at its place at once.
    still: bool,
}

impl<G: Copy + Eq + Hash> Default for ListMotion<G> {
    fn default() -> Self {
        Self {
            space: GlideSpace::new(),
            pick: None,
            rows: Vec::new(),
            known: HashSet::new(),
            lit_at: HashMap::new(),
            fade_at: HashMap::new(),
            moved: HashSet::new(),
            new_groups: HashSet::new(),
            snap: false,
            anew: false,
            still: false,
        }
    }
}

impl<G: Copy + Eq + Hash> ListMotion<G> {
    /// Lets the next drawing begin as if the list had been away, as when other rows are
    /// searched.
    pub fn start_anew(&mut self) {
        self.anew = true;
    }

    /// Lets the next drawing put the rows at their places at once, for a list that is
    /// scrolled along with what came over the rows in sight.
    pub fn stand_still(&mut self) {
        self.still = true;
    }

    /// Takes rows that were read on further down. They are not new to the person.
    pub fn know(&mut self, ids: impl Iterator<Item = i64>) {
        self.known.extend(ids);
    }

    /// Takes what is drawn now: the rows in their order, the opened one, and which are in
    /// sight. `fresh` says that the list was away before.
    pub fn take(
        &mut self,
        rows: &[(i64, G)],
        picked: Option<i64>,
        in_sight: RangeInclusive<usize>,
        fresh: bool,
        cx: &App,
    ) {
        let fresh = std::mem::take(&mut self.anew) || fresh;
        let now = cx.background_executor().now();
        let picked_anew = self.pick.is_some() && self.pick != picked;
        self.pick = picked;
        self.moved.clear();
        self.new_groups.clear();
        let changed = self.rows != rows;
        let still = std::mem::take(&mut self.still);
        self.snap = still || !fresh && picked_anew && !changed;
        if fresh {
            self.lit_at.clear();
            self.fade_at.clear();
        }
        self.lit_at
            .retain(|_, at| now.saturating_duration_since(*at) < LIT);
        self.fade_at
            .retain(|_, at| now.saturating_duration_since(*at) < QUICK);
        if !changed {
            return;
        }
        if !fresh {
            let before: HashMap<i64, G> = self.rows.iter().copied().collect();
            let groups: HashSet<G> = before.values().copied().collect();
            for (index, (id, group)) in rows.iter().enumerate() {
                match before.get(id) {
                    Some(was) if was != group => {
                        self.moved.insert(*id);
                    }
                    Some(_) => {}
                    None if in_sight.contains(&index) => {
                        self.fade_at.insert(*id, now);
                        if !self.known.contains(id) && !cx.reduce_motion() {
                            self.lit_at.insert(*id, now);
                        }
                    }
                    None => {}
                }
                if !groups.contains(group) {
                    self.new_groups.insert(*group);
                }
            }
        }
        self.known.extend(rows.iter().map(|(id, _)| *id));
        self.rows = rows.to_vec();
    }

    /// The title of a group in its place. `key` is a number of its own for each group.
    pub fn title(&self, group: G, key: u64, title: Div, cx: &App) -> AnyElement {
        let title =
            Appear::new(("group-appear", key), title).skip(!self.new_groups.contains(&group));
        self.space
            .glide(("group", key), title)
            .ground(cx.theme().colors.bg)
            .skip(self.snap)
            .into_any_element()
    }

    /// A row in its place.
    pub fn row(&self, id: i64, row: Stateful<Div>, cx: &App) -> AnyElement {
        let colors = cx.theme().colors;
        let key = id as u64;
        let fading = self.fade_at.contains_key(&id);
        let content = if self.lit_at.contains_key(&id) {
            let lit = Lit::new(("row-lit", key), colors.pick, row);
            let body = div().flex().flex_col().w_full().child(lit);
            match fading {
                true => Appear::new(("row-appear", key), body).into_any_element(),
                false => body.into_any_element(),
            }
        } else if fading {
            Appear::new(("row-appear", key), row).into_any_element()
        } else {
            row.into_any_element()
        };
        self.space
            .glide(("row-glide", key), content)
            .ground(colors.bg)
            .on_top(self.moved.contains(&id))
            .skip(self.snap)
            .into_any_element()
    }

    /// The list itself, scrolled by `scroll`, which holds the titles and rows.
    pub fn frame(&self, scroll: Point<Pixels>, list: Stateful<Div>) -> impl IntoElement + use<G> {
        self.space.frame(scroll, list)
    }
}
