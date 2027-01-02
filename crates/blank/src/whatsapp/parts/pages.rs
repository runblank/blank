//! The line under a long list: "1 to 50 of 520", the pages, and how many rows one page shows.

use blank_theme::ActiveTheme;
use blank_ui::{
    Button, PickChoice, PickList, PickListEvent, PickListSize, TextStyles, icons,
    sizes::CORNER_SMALL,
};
use gpui::{
    Context, Div, Entity, EventEmitter, Render, SharedString, Subscription, Window, div,
    prelude::*, px,
};

use super::{amount::count, page_marks::page_marks};
use crate::room::Room;

/// How many rows a page can show.
const SIZES: [u64; 4] = [25, 50, 100, 200];
/// How many rows a page shows until somebody chooses.
const USUAL: u64 = 50;

/// The room between two parts of the line.
const GAP: f32 = 12.0;
/// The width of the choice of how many rows a page shows.
const PICK: f32 = 132.0;
/// About how wide a letter of the small words is.
const LETTER: f32 = 6.5;

/// What [`Pages`] tells its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagesEvent {
    /// Another part of the list is asked for: read [`Pages::limit`] rows after
    /// [`Pages::offset`].
    Changed,
}

/// Which part of a long list is shown. It draws nothing while one page holds everything.
pub struct Pages {
    page: u64,
    per_page: u64,
    total: u64,
    note: Option<SharedString>,
    /// The room at its right end.
    right: f32,
    pick: Option<Entity<PickList>>,
    _picked: Option<Subscription>,
    room: Room,
}

impl Pages {
    /// The first page, with the choice of how many rows a page shows.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let choices =
            SIZES.map(|rows| PickChoice::new(rows.to_string(), format!("{rows} per page")));
        let pick = cx.new(|cx| {
            PickList::new(window, cx)
                .with_size(PickListSize::Low)
                .with_no_none()
                .with_choices(choices.to_vec())
                .with_chosen(USUAL.to_string())
        });
        let picked = cx.subscribe(&pick, |this, _, event, cx| {
            if let PickListEvent::Picked(Some(key)) = event
                && let Ok(rows) = key.parse()
            {
                this.per_page = rows;
                this.page = 1;
                cx.emit(PagesEvent::Changed);
                cx.notify();
            }
        });
        Self {
            right: 20.0,
            pick: Some(pick),
            _picked: Some(picked),
            ..Self::narrow()
        }
    }

    /// The first page, for a narrow place: without the choice of how many rows a page shows.
    pub fn narrow() -> Self {
        Self {
            page: 1,
            per_page: USUAL,
            total: 0,
            note: None,
            right: 16.0,
            pick: None,
            _picked: None,
            room: Room::new(),
        }
    }

    /// Ends so far from the right end of its place, such as over the buttons of a window.
    pub fn right(mut self, right: f32) -> Self {
        self.right = right;
        self
    }

    /// How many rows come before the page shown.
    pub fn offset(&self) -> u64 {
        (self.page - 1) * self.per_page
    }

    /// How many rows the page shows at most.
    pub fn limit(&self) -> u64 {
        self.per_page
    }

    /// Goes back to the first page, for other words, filters or another order.
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        self.page = 1;
        cx.notify();
    }

    /// Takes how many rows the whole list has. Says whether the page shown is gone, such as
    /// after rows were deleted: then it is now the last page, and its rows have to be read.
    pub fn set_total(&mut self, total: u64, cx: &mut Context<Self>) -> bool {
        self.total = total;
        let gone = self.page > self.last();
        self.page = self.page.min(self.last());
        cx.notify();
        gone
    }

    /// Goes to the page that holds the row at `place`, counted from 0. Says whether that is
    /// another page.
    pub fn show_row(&mut self, place: u64, cx: &mut Context<Self>) -> bool {
        let page = (place / self.per_page + 1).clamp(1, self.last());
        let moved = page != self.page;
        self.page = page;
        cx.notify();
        moved
    }

    /// Quiet words at the left, such as how much of a limit is used.
    pub fn set_note(&mut self, note: Option<SharedString>, cx: &mut Context<Self>) {
        self.note = note;
        cx.notify();
    }

    /// Whether the line is drawn. While it isn't, the count stands beside the filters.
    pub fn is_shown(&self) -> bool {
        self.total > self.per_page || (self.per_page != USUAL && self.total > SIZES[0])
    }

    fn last(&self) -> u64 {
        self.total.div_ceil(self.per_page).max(1)
    }

    fn go(&mut self, page: u64, cx: &mut Context<Self>) {
        let page = page.clamp(1, self.last());
        if page != self.page {
            self.page = page;
            cx.emit(PagesEvent::Changed);
            cx.notify();
        }
    }

    /// Goes to the next page, or back to the one before, for keys that go past a page's end.
    pub fn turn(&mut self, forward: bool, cx: &mut Context<Self>) {
        let page = if forward {
            self.page + 1
        } else {
            self.page.saturating_sub(1)
        };
        self.go(page, cx);
    }

    fn arrow(&self, forward: bool, cx: &mut Context<Self>) -> Div {
        let (id, icon, to, off) = if forward {
            let off = self.page >= self.last();
            ("page-next", icons::CHEVRON_RIGHT, self.page + 1, off)
        } else {
            let to = self.page.saturating_sub(1);
            ("page-previous", icons::CHEVRON_LEFT, to, self.page <= 1)
        };
        div().flex_none().child(
            Button::new(id, "")
                .plain()
                .icon_only(icon)
                .low(26.0)
                .disabled(off)
                .on_click(cx.listener(move |this, _, _, cx| this.go(to, cx))),
        )
    }

    fn number(&self, page: u64, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let here = page == self.page;
        div()
            .id(SharedString::from(format!("page-{page}")))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(26.0))
            .min_w(px(26.0))
            .px(px(8.0))
            .rounded(px(CORNER_SMALL))
            .text_button()
            .text_color(if here { colors.ink } else { colors.soft })
            .when(here, |this| this.bg(colors.pick))
            .when(!here, |this| {
                this.cursor_pointer()
                    .hover(move |style| style.bg(colors.btn_over).text_color(colors.ink))
                    .on_click(cx.listener(move |this, _, _, cx| this.go(page, cx)))
            })
            .child(page.to_string())
    }
}

/// Which parts of the line there is room for beside the pages.
#[derive(Clone, Copy)]
struct Fits {
    note: bool,
    pick: bool,
    words: bool,
}

impl Pages {
    /// What stands in `room`. The note goes first, then the choice of how many rows a page
    /// shows, then which rows are shown. The pages always stay.
    fn fits(&self, words: &str, room: f32) -> Fits {
        let wide = |words: &str| words.chars().count() as f32 * LETTER + GAP;
        let numbers = page_marks(self.page, self.last()).into_iter().map(|mark| {
            let digits = mark.map_or(0, |page| page.to_string().len());
            (digits as f32 * 8.0 + 16.0).max(26.0) + 2.0
        });
        let arrows = 2.0 * (30.0 + 4.0);
        let mut left = room - 46.0 - arrows - numbers.sum::<f32>();
        let note = self.note.as_ref().map_or(0.0, |note| wide(note));
        let pick = self.pick.as_ref().map_or(0.0, |_| PICK + GAP);
        let words = wide(words);
        let fits_note = note + pick + words <= left;
        let fits_pick = pick + words <= left;
        if fits_pick {
            left -= pick;
        }
        Fits {
            note: fits_note,
            pick: fits_pick,
            words: words <= left,
        }
    }
}

impl EventEmitter<PagesEvent> for Pages {}

impl Render for Pages {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.is_shown() {
            return div();
        }
        let colors = cx.theme().colors;
        let from = self.offset() + 1;
        let to = (self.offset() + self.per_page).min(self.total);
        let words = format!("{} to {} of {}", count(from), count(to), count(self.total));
        let fits = self.fits(&words, self.room.width(window));
        let mut pages = div().flex().items_center().gap(px(2.0)).mx(px(4.0));
        for mark in page_marks(self.page, self.last()) {
            pages = match mark {
                Some(page) => pages.child(self.number(page, cx)),
                None => pages.child(
                    div()
                        .flex()
                        .justify_center()
                        .w(px(18.0))
                        .text_color(colors.soft)
                        .child("…"),
                ),
            };
        }
        let quiet = |words: SharedString| {
            div()
                .flex_none()
                .whitespace_nowrap()
                .text_meta()
                .text_color(colors.soft)
                .child(words)
        };
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(GAP))
            .h(px(36.0))
            .pl(px(if self.pick.is_some() { 26.0 } else { 20.0 }))
            .pr(px(self.right))
            .border_t_1()
            .border_color(colors.edge)
            .bg(colors.bg)
            .text_body()
            .child(self.room.probe(cx.weak_entity()))
            .children(self.note.clone().filter(|_| fits.note).map(quiet))
            .child(div().flex_1())
            .when(fits.words, |this| this.child(quiet(words.into())))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .child(self.arrow(false, cx))
                    .child(pages)
                    .child(self.arrow(true, cx)),
            )
            .children(
                self.pick
                    .clone()
                    .filter(|_| fits.pick)
                    .map(|pick| div().flex_none().w(px(PICK)).child(pick)),
            )
    }
}
